"""Buttons, menus, and the roll panel."""
from __future__ import annotations

import json
import logging
import re
from dataclasses import dataclass, field

import discord

from . import dice, momentum as M, render
from .core import (
    Ctx, UserError, add_bonus, add_momentum, context, injury_penalty, pay_consolation, post_roll, record,
    refresh_roll_message, settle_vote, take_back_consolation, trait_label, update_pin,
)
from .db import Character, Resources
from .permissions import is_sg
from .sheet import ATTRIBUTES, FACETS, SKILLS, display, norm

log = logging.getLogger(__name__)
# Discord lets a bot edit a private message for 15 minutes after each click, so panels close a little sooner.
PANEL_TIMEOUT = 14 * 60
EXPIRED = "This panel closed after 14 minutes without a click. Run the command again for a fresh one."


class PanelHost:
    """One private panel message, shared by every screen shown in it."""

    def __init__(self, owner_id: int):
        self.owner_id = owner_id
        self.latest: discord.Interaction | None = None
        self.active: discord.ui.View | None = None
        self.views: list[discord.ui.View] = []  # every screen shown here, so a screen to go back to stays alive


class HostedView(discord.ui.View):
    """A screen inside a private panel. Only its owner can click it, and it says so when it expires.

    back, when set, is a coroutine taking the interaction that returns to the screen this one came from.
    """

    def __init__(self, owner_id: int, host: PanelHost | None = None, back=None):
        super().__init__(timeout=PANEL_TIMEOUT)
        self.host = host or PanelHost(owner_id)
        self.host.active = self
        self.host.views.append(self)
        self.back = back

    async def interaction_check(self, interaction: discord.Interaction) -> bool:
        if interaction.user.id != self.host.owner_id:
            await say(interaction, "This panel belongs to someone else. Run the command to open your own.")
            return False
        self.host.latest = interaction
        for view in self.host.views:
            if not view.is_finished():
                view._refresh_timeout()
        return True

    def take_over(self, view: "HostedView") -> "HostedView":
        """Hand this panel's message to another screen."""
        view.host = self.host
        self.host.active = view
        if view not in self.host.views:
            self.host.views.append(view)
        self.stop()
        return view

    async def on_timeout(self) -> None:
        if self.host.active is not self or self.host.latest is None:
            return
        try:
            await self.host.latest.edit_original_response(content=EXPIRED, embed=None, view=None, attachments=[])
        except discord.HTTPException:
            pass


async def say(interaction: discord.Interaction, text: str) -> None:
    if interaction.response.is_done():
        await interaction.followup.send(text, ephemeral=True)
    else:
        await interaction.response.send_message(text, ephemeral=True)


async def guarded(interaction: discord.Interaction, coro) -> None:
    try:
        await coro
    except UserError as exc:
        await say(interaction, str(exc))
    except Exception:
        log.exception("Button failed")
        await say(interaction, "Something went wrong. The error is in the bot's log.")


# Roll panel

@dataclass
class PanelState:
    char_id: int
    attribute: str | None = None
    skill: str | None = None
    bonuses: list[str] = field(default_factory=list)
    facet: str | None = None
    enh: int = 0
    dice: int = 0
    momentum: int = 0
    difficulty: int | None = None
    complication: int = 0
    again: int = 10
    injury: bool = False
    note: str = ""
    page: str = "main"
    bonus_page: int = 0
    quick: str | None = None
    request_id: int | None = None
    locked: bool = False  # Difficulty and Complication set by the SG
    hidden: bool = False
    opposed: tuple[str, int] | None = None
    secret: bool = False  # SG only: the result goes only to the SG


class RollPanel(HostedView):
    def __init__(self, ctx: Ctx, char: Character, res: Resources, state: PanelState,
                 host: PanelHost | None = None, back=None):
        super().__init__(ctx.user.id, host, back)
        self.ctx = ctx
        self.char = char
        self.res = res
        self.state = state
        self.owner_id = ctx.user.id
        self.saved_note: str | None = None  # shown once, after Save Roll Setup
        self.rebuild()

    @property
    def sheet(self):
        return self.char.sheet

    def bonus_label(self) -> str:
        """The Bonuses button says how many the sheet has, so they're hard to forget."""
        total = len(self.bonuses())
        if not total:
            return "Bonuses ▸"
        picked = sum(1 for b in self.bonuses() if b.name in self.state.bonuses)
        return f"Bonuses {picked} of {total} ▸" if picked else f"Bonuses ({total}) ▸"

    def bonuses(self):
        """The sheet's bonuses that can apply to the Skill picked now."""
        return self.sheet.bonuses_for(self.state.skill)

    def max_momentum(self) -> int:
        return M.max_spend(self.ctx.session.momentum) if self.ctx.session else 0

    def spec(self) -> dice.RollSpec:
        s, sheet = self.state, self.sheet
        if not s.attribute and not s.skill and s.dice > 0:
            # A plain pool, for a roll that isn't built from the sheet.
            pool, label = s.dice, f"{s.dice} dice"
        elif not s.attribute or not s.skill:
            raise UserError("Pick an Attribute and a Skill first. For plain dice, use Dice + on the Adjust page.")
        else:
            pool = sheet.trait_value(s.attribute) + sheet.trait_value(s.skill) + s.dice
            label = f"{trait_label(s.attribute, sheet)} + {trait_label(s.skill, sheet)}"
            if s.dice:
                label += f" {'+' if s.dice > 0 else '−'} {abs(s.dice)}"
        enh, notes = s.enh, []
        if s.enh:
            notes.append(f"+{s.enh}" if s.enh > 0 else str(s.enh))
        for name in s.bonuses:
            b = sheet.bonus(name)
            if b and b.fits(s.skill):
                enh += b.value
                notes.append(b.label)
        comps, comp_notes = [], []
        if s.complication:
            comps.append(s.complication)
            comp_notes.append(f"+{s.complication} set")
        pen = injury_penalty(self.res)
        if s.injury and pen:
            comps.append(pen[0])
            comp_notes.append(pen[1])
        return dice.RollSpec(
            label=label, pool=max(pool, 0), target=sheet.target, again=s.again, enhancement=enh,
            enhancement_notes=notes, difficulty=s.difficulty if s.difficulty is not None else 1,
            difficulty_hidden=s.hidden, complications=comps, complication_notes=comp_notes,
            momentum=s.momentum, note=s.note, skill=s.skill or "",
        )

    def embed(self) -> discord.Embed:
        s = self.state
        e = discord.Embed(title=f"Roll for {self.sheet.roll_name}", color=discord.Color.dark_teal())
        try:
            spec = self.spec()
            facet = self.sheet.facets.get(s.facet, 0) if s.facet else 0
            lines = [f"**{spec.label}**: {spec.pool} dice"]
            if s.momentum:
                lines[0] += f" + {s.momentum} Momentum dice"
            if spec.enhancement or facet:
                lines.append(f"Enhancement +{spec.enhancement + facet}" + (f" (includes {s.facet.title()} Facet, costs 1 Inspiration)" if facet else ""))
            if s.hidden:
                lines.append("Difficulty set by the SG")
            else:
                lines.append(f"Difficulty {spec.difficulty}" + ("" if s.difficulty is not None else " (not set)"))
            if spec.complications:
                lines.append("Complications " + ", ".join(f"+{c}" for c in spec.complications))
            if s.again != 10:
                lines.append(f"{s.again}-again")
            if s.opposed:
                lines.append(f"Opposed by {s.opposed[0]}")
            if s.note:
                lines.append(f"*{s.note}*")
            if s.secret:
                lines.append("**Secret**: only you see the result")
            e.description = "\n".join(lines)
        except UserError:
            e.description = ("Pick an Attribute and a Skill, or a saved roll setup.\n"
                             "For plain dice that aren't on your sheet, press Adjust and use Dice +.")
        if self.saved_note:
            e.description = f"✓ {self.saved_note}\n\n" + (e.description or "")
        info = [f"Inspiration {self.res.inspiration}"]
        if self.ctx.session:
            info.append(f"Momentum pool {self.ctx.session.momentum}, spend up to {self.max_momentum()}")
        else:
            info.append("No session here, so no Momentum")
        e.set_footer(text=" · ".join(info))
        return e

    def rebuild(self) -> None:
        # At most three buttons a row, so they're easy to tap on a phone.
        self.clear_items()
        s, sheet = self.state, self.sheet
        if s.page == "main":
            row = 0
            if sheet.quick_rolls:
                self.add_item(QuickSelect(self, row))
                row += 1
            self.add_item(AttributeSelect(self, row))
            self.add_item(SkillSelect(self, row + 1))
            r = row + 2
            self.add_item(RollButton(self, r))
            self.add_item(PageButton(self, "bonuses", self.bonus_label(), r))
            self.add_item(PageButton(self, "adjust", "Adjust ▸", r))
            if r + 1 <= 4:
                self.add_item(NoteButton(self, r + 1))
                self.add_item(SaveSetupButton(self, r + 1))
                self.add_item(CancelButton(self, r + 1))
        elif s.page == "bonuses":
            row = 0
            if self.bonuses():
                self.add_item(BonusSelect(self, row))
                row += 1
            self.add_item(FacetSelect(self, row))
            self.add_item(Step(self, "enh", -1, "Enh −", row + 1))
            self.add_item(Step(self, "enh", +1, "Enh +", row + 1))
            if len(self.bonuses()) > 25:
                self.add_item(BonusPageButton(self, row + 1))
            self.add_item(RollButton(self, row + 2))
            self.add_item(NoteButton(self, row + 2))
            self.add_item(PageButton(self, "main", "◂ Back", row + 2))
        else:
            no_mom = not self.ctx.session or s.secret
            self.add_item(Step(self, "momentum", -1, "Mom −", 0, disabled=no_mom))
            self.add_item(Step(self, "momentum", +1, "Mom +", 0, disabled=no_mom))
            self.add_item(AgainButton(self, 0))
            self.add_item(Step(self, "dice", -1, "Dice −", 1))
            self.add_item(Step(self, "dice", +1, "Dice +", 1))
            if self.res.injuries:
                self.add_item(InjuryToggle(self, 1))
            self.add_item(Step(self, "difficulty", -1, "Diff −", 2, disabled=s.locked))
            self.add_item(Step(self, "difficulty", +1, "Diff +", 2, disabled=s.locked))
            if self.ctx.sg and not s.request_id:
                self.add_item(SecretToggle(self, 2))
            self.add_item(Step(self, "complication", -1, "Comp −", 3, disabled=s.locked))
            self.add_item(Step(self, "complication", +1, "Comp +", 3, disabled=s.locked))
            self.add_item(RollButton(self, 4))
            self.add_item(PageButton(self, "main", "◂ Back", 4))

    async def refresh(self, interaction: discord.Interaction) -> None:
        self.rebuild()
        embed = self.embed()
        self.saved_note = None
        await interaction.response.edit_message(embed=embed, view=self)


class QuickSelect(discord.ui.Select):
    def __init__(self, panel: RollPanel, row: int):
        options = [
            discord.SelectOption(label=q.name[:100], value=str(i), default=panel.state.quick == str(i),
                                 description=f"{display(q.attribute)} + {trait_label(q.skill, panel.sheet)}"[:100])
            for i, q in enumerate(panel.sheet.quick_rolls[:25])
        ]
        super().__init__(placeholder="Saved roll setups", options=options, row=row)
        self.panel = panel

    async def callback(self, interaction: discord.Interaction):
        s = self.panel.state
        q = self.panel.sheet.quick_rolls[int(self.values[0])]
        if s.skill != q.skill:
            s.bonus_page = 0  # other bonuses apply now
        s.quick, s.attribute, s.skill = self.values[0], q.attribute, q.skill
        s.bonuses = [b.name for b in (self.panel.sheet.bonus(n) for n in q.bonuses) if b and b.fits(q.skill)]
        if q.note and not s.note:
            s.note = q.note
        await self.panel.refresh(interaction)


class AttributeSelect(discord.ui.Select):
    def __init__(self, panel: RollPanel, row: int):
        sheet = panel.sheet
        options = [
            discord.SelectOption(label=f"{display(a)} {sheet.attributes[a]}", value=a, default=panel.state.attribute == a)
            for a in ATTRIBUTES
        ]
        super().__init__(placeholder="Attribute", options=options, row=row)
        self.panel = panel

    async def callback(self, interaction: discord.Interaction):
        self.panel.state.attribute = self.values[0]
        self.panel.state.quick = None
        await self.panel.refresh(interaction)


class SkillSelect(discord.ui.Select):
    def __init__(self, panel: RollPanel, row: int):
        sheet = panel.sheet
        options = [
            discord.SelectOption(label=f"{display(k)} {sheet.skills[k]}", value=k, default=panel.state.skill == k)
            for k in SKILLS
        ]
        for p in sheet.paths[: 25 - len(options)]:
            value = "path:" + norm(p.name)
            options.append(discord.SelectOption(label=f"Path: {p.name} {p.rating}"[:100], value=value,
                                                default=panel.state.skill == value))
        super().__init__(placeholder="Skill or Path", options=options, row=row)
        self.panel = panel

    async def callback(self, interaction: discord.Interaction):
        if self.panel.state.skill != self.values[0]:
            self.panel.state.bonus_page = 0  # other bonuses apply now
        self.panel.state.skill = self.values[0]
        self.panel.state.quick = None
        await self.panel.refresh(interaction)


class BonusSelect(discord.ui.Select):
    def __init__(self, panel: RollPanel, row: int):
        start = panel.state.bonus_page * 25
        page = panel.bonuses()[start:start + 25]
        options = [
            discord.SelectOption(label=b.label[:100], value=b.name, default=b.name in panel.state.bonuses,
                                 description=(b.applies_to or b.kind)[:100])
            for b in page
        ]
        super().__init__(placeholder="Bonuses that apply", options=options, min_values=0, max_values=len(options), row=row)
        self.panel = panel
        self.page_names = [b.name for b in page]

    async def callback(self, interaction: discord.Interaction):
        s = self.panel.state
        s.bonuses = [n for n in s.bonuses if n not in self.page_names] + list(self.values)
        await self.panel.refresh(interaction)


class FacetSelect(discord.ui.Select):
    def __init__(self, panel: RollPanel, row: int):
        options = [discord.SelectOption(label="No Facet", value="none", default=panel.state.facet is None)]
        for f in FACETS:
            rating = panel.sheet.facets.get(f, 0)
            if rating:
                options.append(discord.SelectOption(
                    label=f"{f.title()} Facet +{rating}", value=f, default=panel.state.facet == f,
                    description="Costs 1 Inspiration"))
        super().__init__(placeholder="Spend Inspiration on a Facet", options=options, row=row,
                         disabled=len(options) == 1 or panel.res.inspiration < 1)
        self.panel = panel

    async def callback(self, interaction: discord.Interaction):
        self.panel.state.facet = None if self.values[0] == "none" else self.values[0]
        await self.panel.refresh(interaction)


class Step(discord.ui.Button):
    LIMITS = {"enh": (-10, 20), "dice": (-20, 20), "difficulty": (0, 20), "complication": (0, 10), "momentum": (0, 60)}

    def __init__(self, panel: RollPanel, attr: str, delta: int, label: str, row: int, disabled: bool = False):
        super().__init__(label=label, style=discord.ButtonStyle.secondary, row=row, disabled=disabled)
        self.panel, self.attr, self.delta = panel, attr, delta

    async def callback(self, interaction: discord.Interaction):
        s = self.panel.state
        current = getattr(s, self.attr)
        if self.attr == "difficulty" and current is None:
            current = 1
        low, high = self.LIMITS[self.attr]
        if self.attr == "momentum":
            high = self.panel.max_momentum()
        setattr(s, self.attr, max(low, min(high, current + self.delta)))
        await self.panel.refresh(interaction)


class AgainButton(discord.ui.Button):
    def __init__(self, panel: RollPanel, row: int):
        super().__init__(label=f"{panel.state.again}-again", style=discord.ButtonStyle.secondary, row=row)
        self.panel = panel

    async def callback(self, interaction: discord.Interaction):
        s = self.panel.state
        s.again = {10: 9, 9: 8, 8: 10}[s.again]
        await self.panel.refresh(interaction)


class InjuryToggle(discord.ui.Button):
    def __init__(self, panel: RollPanel, row: int):
        pen = injury_penalty(panel.res)
        on = panel.state.injury
        super().__init__(label=f"{'✓ ' if on else ''}{pen[1]} +{pen[0]}", row=row,
                         style=discord.ButtonStyle.danger if on else discord.ButtonStyle.secondary)
        self.panel = panel

    async def callback(self, interaction: discord.Interaction):
        self.panel.state.injury = not self.panel.state.injury
        await self.panel.refresh(interaction)


class BonusPageButton(discord.ui.Button):
    def __init__(self, panel: RollPanel, row: int):
        pages = (len(panel.bonuses()) + 24) // 25
        super().__init__(label=f"Bonuses {panel.state.bonus_page + 1}/{pages}", row=row)
        self.panel, self.pages = panel, pages

    async def callback(self, interaction: discord.Interaction):
        self.panel.state.bonus_page = (self.panel.state.bonus_page + 1) % self.pages
        await self.panel.refresh(interaction)


class PageButton(discord.ui.Button):
    def __init__(self, panel: RollPanel, page: str, label: str, row: int):
        super().__init__(label=label, style=discord.ButtonStyle.primary, row=row)
        self.panel, self.page = panel, page

    async def callback(self, interaction: discord.Interaction):
        self.panel.state.page = self.page
        await self.panel.refresh(interaction)


class SaveSetupButton(discord.ui.Button):
    """Saves the Attribute, Skill, bonuses, and note for next time. Never the dice."""

    def __init__(self, panel: RollPanel, row: int):
        s = panel.state
        super().__init__(label="Save Roll Setup", style=discord.ButtonStyle.secondary, row=row,
                         disabled=not (s.attribute and s.skill))
        self.panel = panel

    async def callback(self, interaction: discord.Interaction):
        await interaction.response.send_modal(SaveSetupModal(self.panel))


class SaveSetupModal(discord.ui.Modal, title="Save Roll Setup"):
    def __init__(self, panel: RollPanel):
        super().__init__()
        self.panel = panel
        s, sheet = panel.state, panel.sheet
        pool = f"{trait_label(s.attribute, sheet)} + {trait_label(s.skill, sheet)}"
        parts = [f"**{pool}**"]
        bonuses = [b.label for b in (sheet.bonus(n) for n in s.bonuses) if b and b.fits(s.skill)]
        if bonuses:
            parts.append(", ".join(bonuses))
        if s.note:
            parts.append("your note")
        saves = parts[0] if len(parts) == 1 else ", ".join(parts[:-1]) + (", and " if len(parts) > 2 else " and ") + parts[-1]
        self.add_item(discord.ui.TextDisplay(
            f"Saves {saves}, so you can pick them again from Saved roll setups. "
            "It doesn't save this roll's result: the dice are rolled fresh every time."))
        current = sheet.quick_rolls[int(s.quick)].name if s.quick is not None else ""
        self.setup_name = discord.ui.TextInput(max_length=60, default=current or pool)
        self.add_item(discord.ui.Label(text="Name", component=self.setup_name,
                                       description="Using an existing name replaces that setup."))

    async def on_submit(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        from .sheet import SheetError, save_setup

        panel, s = self.panel, self.panel.state
        store = panel.ctx.store
        char = await store.get_character(panel.char.id)
        bonuses = [b.name for b in (char.sheet.bonus(n) for n in s.bonuses) if b and b.fits(s.skill)]
        try:
            text, sheet, replaced = save_setup(char.sheet_yaml, char.sheet, str(self.setup_name.value),
                                               s.attribute, s.skill, bonuses, s.note)
        except SheetError as exc:
            raise UserError(" ".join(exc.problems)) from None
        await store.update_sheet_yaml(char.id, text)
        panel.char = await store.get_character(char.id)
        name = str(self.setup_name.value).strip()
        index = next(i for i, q in enumerate(panel.sheet.quick_rolls) if norm(q.name) == norm(name))
        s.quick = str(index) if index < 25 else None
        panel.saved_note = f"{'Updated' if replaced else 'Saved'} roll setup: {name}. The dice are rolled fresh every time."
        await panel.refresh(interaction)


class NoteModal(discord.ui.Modal, title="What are you attempting?"):
    note = discord.ui.TextInput(label="Note", max_length=200, required=False)

    def __init__(self, panel: RollPanel):
        super().__init__()
        self.panel = panel
        self.note.default = panel.state.note

    async def on_submit(self, interaction: discord.Interaction):
        self.panel.state.note = str(self.note.value or "").strip()
        await self.panel.refresh(interaction)


class NoteButton(discord.ui.Button):
    def __init__(self, panel: RollPanel, row: int):
        super().__init__(label="Note", style=discord.ButtonStyle.secondary, row=row)
        self.panel = panel

    async def callback(self, interaction: discord.Interaction):
        await interaction.response.send_modal(NoteModal(self.panel))


class SecretToggle(discord.ui.Button):
    def __init__(self, panel: RollPanel, row: int):
        on = panel.state.secret
        super().__init__(label=f"{'✓ ' if on else ''}Secret", row=row,
                         style=discord.ButtonStyle.primary if on else discord.ButtonStyle.secondary)
        self.panel = panel

    async def callback(self, interaction: discord.Interaction):
        self.panel.state.secret = not self.panel.state.secret
        if self.panel.state.secret:
            self.panel.state.momentum = 0
        await self.panel.refresh(interaction)


class CancelButton(discord.ui.Button):
    def __init__(self, panel: RollPanel, row: int):
        back = panel.back is not None
        super().__init__(label="◂ Back" if back else "Cancel", row=row,
                         style=discord.ButtonStyle.primary if back else discord.ButtonStyle.danger)
        self.panel = panel

    async def callback(self, interaction: discord.Interaction):
        if self.panel.back is not None:
            self.panel.stop()
            await guarded(interaction, self.panel.back(interaction))
            return
        self.panel.stop()
        await interaction.response.edit_message(content="Roll cancelled.", embed=None, view=None)


class RollButton(discord.ui.Button):
    def __init__(self, panel: RollPanel, row: int):
        super().__init__(label="Roll", style=discord.ButtonStyle.success, row=row, emoji="🎲")
        self.panel = panel

    async def callback(self, interaction: discord.Interaction):
        panel = self.panel
        try:
            spec = panel.spec()
        except UserError as exc:
            await say(interaction, str(exc))
            return
        await interaction.response.edit_message(content="Rolling…", embed=None, view=None)
        panel.stop()
        ctx = await context(interaction)  # fresh session numbers
        s = panel.state
        if s.request_id:
            req = await ctx.store.get_request(s.request_id)
            if req and req["used"]:
                await interaction.edit_original_response(content="That roll request was already used.")
                return
        try:
            shown = await post_roll(ctx, character=panel.char, actor=panel.sheet.roll_name, spec=spec, facet=s.facet,
                                    request_id=s.request_id, opposed=s.opposed, secret=s.secret)
        except UserError as exc:
            await interaction.edit_original_response(content=str(exc))
            return
        if s.request_id:
            await ctx.store.use_request(s.request_id)
        if shown:
            await interaction.edit_original_response(content=f"🔒 {shown[0]}", embed=shown[1],
                                                     attachments=[shown[2]] if shown[2] else [])
            return
        if panel.back is not None:
            await panel.back(interaction, "Rolled.")
            return
        await interaction.edit_original_response(content="Rolled. Run /roll again for another.")


async def open_panel(interaction: discord.Interaction, ctx: Ctx, char: Character, state: PanelState,
                     host: PanelHost | None = None, back=None) -> None:
    """Show the roll panel: in a new private message, or in place of the screen in host's message."""
    res = await ctx.store.resources(char, ctx.session)
    panel = RollPanel(ctx, char, res, state, host=host, back=back)
    if host is not None:
        await interaction.response.edit_message(content=None, embed=panel.embed(), view=panel, attachments=[])
    else:
        await interaction.response.send_message(embed=panel.embed(), view=panel, ephemeral=True)


# Buttons on posted messages. These keep working after the bot restarts.

def roll_view(roll_id: int, *, vote_id: int | None, can_spend: bool, can_reroll: bool,
              sg: bool = False, can_bonus: bool = True) -> discord.ui.View | None:
    # Votes on the first row, the roller's buttons on the next, the SG's last. At most three a row.
    view = discord.ui.View(timeout=None)
    row = 0
    if vote_id:
        for choice in ("y", "n"):
            item = VoteButton(vote_id, choice)
            item.row = row
            view.add_item(item)
        row += 1
    actions = []
    if can_spend:
        actions.append(SpendButton(roll_id))
    if can_reroll:
        actions.append(RerollButton(roll_id))
    if can_bonus:
        actions.append(AddBonusButton(roll_id))
    for item in actions:
        item.row = row
        view.add_item(item)
    if actions:
        row += 1
    if sg:
        item = SGRollButton(roll_id)
        item.row = row
        view.add_item(item)
    return view if view.children else None


class VoteButton(discord.ui.DynamicItem[discord.ui.Button], template=r"sp:vote:(?P<vid>\d+):(?P<c>[yn])"):
    def __init__(self, vote_id: int, choice: str):
        approve = choice == "y"
        super().__init__(discord.ui.Button(
            label="Approve Momentum" if approve else "Reject Momentum",
            style=discord.ButtonStyle.success if approve else discord.ButtonStyle.danger,
            custom_id=f"sp:vote:{vote_id}:{choice}"))
        self.vote_id, self.approve = vote_id, approve

    @classmethod
    async def from_custom_id(cls, interaction, item, match: re.Match):
        return cls(int(match["vid"]), match["c"])

    async def callback(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        bot = interaction.client
        vote = await bot.store.get_vote(self.vote_id)
        if vote is None or vote.status != "open":
            raise UserError("That vote is already closed.")
        session = await bot.store.get_session(vote.session_id)
        campaign = bot.get_channel(session.game_channel_id)
        user = interaction.user
        if is_sg(user, campaign):
            await interaction.response.send_message("Done. Your call as SG settles it.", ephemeral=True)
            await settle_vote(bot, vote.id, "passed" if self.approve else "rejected",
                              note=f"SG {'approved' if self.approve else 'vetoed'}")
            return
        if user.id == vote.requester_id:
            raise UserError("You asked for this spend, so you already count as a yes.")
        if user.id not in vote.voters:
            raise UserError("Only players in this session vote on Momentum.")
        vote = await bot.store.cast_ballot(vote.id, user.id, self.approve)
        await interaction.response.send_message("Vote recorded.", ephemeral=True)
        if self.approve and vote.missing() and vote.roll_id is None and vote.message_id:
            # Show who's approved and who's left on the vote's own post.
            channel = bot.get_channel(vote.channel_id)
            if channel:
                try:
                    await channel.get_partial_message(vote.message_id).edit(
                        content=render.vote_text(vote), allowed_mentions=discord.AllowedMentions.none())
                except discord.HTTPException:
                    pass
        if not self.approve:
            await settle_vote(bot, vote.id, "rejected", note=f"{user.display_name} rejected")
        elif not vote.missing():
            await settle_vote(bot, vote.id, "passed", note="everyone approved")


class SpendButton(discord.ui.DynamicItem[discord.ui.Button], template=r"sp:spend:(?P<rid>\d+)"):
    def __init__(self, roll_id: int):
        super().__init__(discord.ui.Button(label="Spend Momentum", style=discord.ButtonStyle.primary,
                                           custom_id=f"sp:spend:{roll_id}"))
        self.roll_id = roll_id

    @classmethod
    async def from_custom_id(cls, interaction, item, match):
        return cls(int(match["rid"]))

    async def callback(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        bot = interaction.client
        row = await bot.store.get_roll(self.roll_id)
        if row["user_id"] != interaction.user.id:
            raise UserError("Only the player who rolled can add Momentum to it.")
        payload = json.loads(row["payload"])
        if payload.get("momentum_status"):
            raise UserError("This roll already has Momentum on it.")
        session = await bot.store.get_session(row["session_id"]) if row["session_id"] else None
        if session is None or not session.active:
            raise UserError("This roll's session has ended.")
        limit = M.max_spend(session.momentum)
        if limit < 1:
            raise UserError(f"The pool has {session.momentum} Momentum, which is too little to spend.")
        view = discord.ui.View(timeout=300)
        view.add_item(SpendAmount(self.roll_id, limit))
        await interaction.response.send_message(f"Add how much Momentum? Up to {limit}.", view=view, ephemeral=True)


class SpendAmount(discord.ui.Select):
    def __init__(self, roll_id: int, limit: int):
        options = [discord.SelectOption(label=f"{n} Momentum, {n} extra dice", value=str(n)) for n in range(1, min(limit, 25) + 1)]
        super().__init__(placeholder="Amount", options=options)
        self.roll_id = roll_id

    async def callback(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        bot = interaction.client
        store = bot.store
        amount = int(self.values[0])
        row = await store.get_roll(self.roll_id)
        payload = json.loads(row["payload"])
        if payload.get("momentum_status"):
            raise UserError("This roll already has Momentum on it.")
        session = await store.get_session(row["session_id"])
        if amount > M.max_spend(session.momentum):
            raise UserError("The pool changed. Try a smaller amount.")
        result = dice.RollResult.from_dict(payload["result"])
        dice.add_momentum_dice(result, amount)
        payload["result"] = result.to_dict()
        payload["momentum_status"] = "pending"
        # A failure already paid Consolation. That Momentum comes back out while the vote decides.
        paid = take_back_consolation(payload)
        await store.update_roll(self.roll_id, payload=payload, consolation_paid=False)
        game = await store.get_game(session.game_channel_id)
        if paid:
            await add_momentum(bot, game, session, -paid, f"{row['actor']}'s failure is being revisited with Momentum", None)
        await store.change_momentum(session, -amount, f"{row['actor']} spends {amount} after rolling (pending vote)", interaction.user.id)
        from .core import voters_for
        voters = await voters_for(store, session, interaction.user.id)
        vote = await store.create_vote(session=session, roll_id=self.roll_id, requester_id=interaction.user.id,
                                       character_id=row["character_id"], amount=amount,
                                       reason=f"+{amount} dice on {result.spec.label}", voters=voters, hours=game.vote_hours)
        await store.set_vote_message(vote.id, row["channel_id"], row["message_id"])
        await interaction.response.edit_message(content="Momentum dice rolled. The vote is on the result.", view=None)
        await refresh_roll_message(bot, self.roll_id, redraw="momentum")
        await update_pin(bot, session)
        if not voters:
            await settle_vote(bot, vote.id, "passed", note="no other players to ask")


class RerollModal(discord.ui.Modal, title="Reroll"):
    edge = discord.ui.TextInput(label="Which Edge or ability allows the reroll?", max_length=80)

    def __init__(self, roll_id: int):
        super().__init__()
        self.roll_id = roll_id

    async def on_submit(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        bot = interaction.client
        store = bot.store
        row = await store.get_roll(self.roll_id)
        if row["rerolled"]:
            raise UserError("This roll was already rerolled.")
        payload = json.loads(row["payload"])
        result = dice.RollResult.from_dict(payload["result"])
        payload["reroll_of"] = {"base": result.base, "momentum_dice": result.momentum_dice}
        payload["reroll_edge"] = str(self.edge.value).strip()
        new = dice.perform(result.spec)
        payload["result"] = new.to_dict()
        session = await store.get_session(row["session_id"]) if row["session_id"] else None
        game = await store.get_game(row["game_channel_id"])
        paid = take_back_consolation(payload)
        await store.update_roll(self.roll_id, payload=payload, rerolled=True, consolation_paid=False)
        if paid and session and session.active:
            await add_momentum(bot, game, session, -paid, f"{row['actor']}'s Consolation removed by a reroll", None)
        await interaction.response.send_message("Rerolled.", ephemeral=True)
        await refresh_roll_message(bot, self.roll_id, redraw="all")
        await pay_consolation(bot, game, self.roll_id)
        await record(bot, game, f"{row['actor']} rerolled {result.spec.label} using {payload['reroll_edge']}.",
                     channel_id=row["channel_id"], character_id=row["character_id"])


class RerollButton(discord.ui.DynamicItem[discord.ui.Button], template=r"sp:reroll:(?P<rid>\d+)"):
    def __init__(self, roll_id: int):
        super().__init__(discord.ui.Button(label="Reroll", style=discord.ButtonStyle.secondary,
                                           custom_id=f"sp:reroll:{roll_id}"))
        self.roll_id = roll_id

    @classmethod
    async def from_custom_id(cls, interaction, item, match):
        return cls(int(match["rid"]))

    async def callback(self, interaction: discord.Interaction):
        bot = interaction.client
        row = await bot.store.get_roll(self.roll_id)
        char = await bot.store.get_character(row["character_id"]) if row["character_id"] else None
        if char is None or (char.owner_id != interaction.user.id and row["user_id"] != interaction.user.id):
            await say(interaction, "Only the character's player can reroll this.")
            return
        if row["rerolled"]:
            await say(interaction, "This roll was already rerolled.")
            return
        vote = await bot.store.vote_for_roll(self.roll_id)
        if vote and vote.status == "open":
            await say(interaction, "Wait for the Momentum vote to finish before rerolling.")
            return
        await interaction.response.send_modal(RerollModal(self.roll_id))


class AddBonusButton(discord.ui.DynamicItem[discord.ui.Button], template=r"sp:bonus:(?P<rid>\d+)"):
    """Add a forgotten bonus after the roll. Enhancement never changes the dice, so the result is the
    same as if it had been picked first."""

    def __init__(self, roll_id: int):
        super().__init__(discord.ui.Button(label="Add Bonus", style=discord.ButtonStyle.secondary,
                                           custom_id=f"sp:bonus:{roll_id}"))
        self.roll_id = roll_id

    @classmethod
    async def from_custom_id(cls, interaction, item, match):
        return cls(int(match["rid"]))

    async def callback(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        ctx = await context(interaction)
        row = await ctx.store.get_roll(self.roll_id)
        if row is None:
            raise UserError("That roll is gone.")
        char = await ctx.store.get_character(row["character_id"]) if row["character_id"] else None
        is_owner = char is not None and char.owner_id == interaction.user.id
        if not (ctx.sg or is_owner or row["user_id"] == interaction.user.id):
            raise UserError("Only the player who rolled or the SG can add a bonus to this roll.")
        if row["session_id"]:
            session = await ctx.store.get_session(row["session_id"])
            if session is not None and not session.active:
                raise UserError("This roll's session has ended.")
        payload = json.loads(row["payload"])
        spec = dice.RollResult.from_dict(payload["result"]).spec
        options = []
        if char:
            options = [b for b in char.sheet.bonuses_for(spec.skill)
                       if not any(note.startswith(b.label) for note in spec.enhancement_notes)
                       and (is_owner or not b.secret)]
        opposed = payload.get("opposed")
        view = AddBonusView(self.roll_id, interaction.user.id, ctx.sg, options,
                            opposed["name"] if opposed and ctx.sg else None, bool(spec.difficulty_hidden))
        text = (f"Add a bonus to {row['actor']}'s roll. Enhancement doesn't change the dice, "
                "so this gives the same result as picking it before rolling.")
        await interaction.response.send_message(text, view=view, ephemeral=True,
                                                allowed_mentions=discord.AllowedMentions.none())


class AddBonusView(discord.ui.View):
    def __init__(self, roll_id: int, user_id: int, sg: bool, options, opponent: str | None, hidden: bool):
        super().__init__(timeout=PANEL_TIMEOUT)
        self.roll_id, self.user_id, self.sg, self.hidden = roll_id, user_id, sg, hidden
        self.bonuses = {b.name: b for b in options[:25]}
        self.picked: list[str] = []
        if self.bonuses:
            select = discord.ui.Select(
                placeholder="Bonuses from the sheet", min_values=0, max_values=len(self.bonuses), row=0,
                options=[discord.SelectOption(label=b.label[:100], value=b.name,
                                              description=(b.applies_to or b.kind)[:100])
                         for b in self.bonuses.values()],
            )
            select.callback = self._pick
            self.add_item(select)
        self.add = discord.ui.Button(label="Add to Roll", style=discord.ButtonStyle.success, row=1, disabled=True)
        self.add.callback = self._add_picked
        self.add_item(self.add)
        other = discord.ui.Button(label="Other Bonus", style=discord.ButtonStyle.secondary, row=1)
        other.callback = lambda i: i.response.send_modal(BonusModal(self, opponent=None))
        self.add_item(other)
        if opponent:
            opp = discord.ui.Button(label=f"Add to {opponent}"[:80], style=discord.ButtonStyle.secondary, row=1)
            opp.callback = lambda i: i.response.send_modal(BonusModal(self, opponent=opponent))
            self.add_item(opp)

    async def interaction_check(self, interaction: discord.Interaction) -> bool:
        return interaction.user.id == self.user_id

    async def _pick(self, interaction: discord.Interaction):
        self.picked = list(interaction.data.get("values", []))
        self.add.disabled = not self.picked
        for item in self.children:
            if isinstance(item, discord.ui.Select):
                for option in item.options:
                    option.default = option.value in self.picked
        await interaction.response.edit_message(view=self)

    async def _add_picked(self, interaction: discord.Interaction):
        items = [(b.name, b.value) for name in self.picked if (b := self.bonuses.get(name))]
        await guarded(interaction, self.apply(interaction, items, opponent=False))

    async def apply(self, interaction: discord.Interaction, items: list[tuple[str, int]], opponent: bool):
        if not items:
            raise UserError("Pick a bonus first.")
        payload = await add_bonus(interaction.client, self.roll_id, items, by=interaction.user.display_name,
                                  opponent=opponent)
        added = ", ".join(f"{name} +{value}" for name, value in items)
        if self.hidden and not self.sg:
            text = f"Added {added}. The SG has the new result."
        else:
            row = await interaction.client.store.get_roll(self.roll_id)
            text = f"Added {added}. Now: {render.sg_outcome_line(row['actor'], payload)}"
        await interaction.response.edit_message(content=text, view=None,
                                                allowed_mentions=discord.AllowedMentions.none())
        self.stop()


class BonusModal(discord.ui.Modal):
    bonus_name = discord.ui.TextInput(label="What's the bonus?", max_length=60, placeholder="Keen Sense (Sight)")
    amount = discord.ui.TextInput(label="Enhancement", max_length=2, default="1")

    def __init__(self, view: AddBonusView, opponent: str | None):
        super().__init__(title=f"Add a Bonus to {opponent}"[:45] if opponent else "Add a Bonus")
        self.panel, self.opponent = view, opponent

    async def on_submit(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        try:
            value = int(str(self.amount.value).strip().lstrip("+"))
        except ValueError:
            raise UserError("Enhancement should be a number, like 1 or 2.") from None
        if not 1 <= value <= 10:
            raise UserError("Enhancement should be from 1 to 10.")
        name = str(self.bonus_name.value).strip()
        if not name:
            raise UserError("Name the bonus, like Keen Sense or Good Lighting.")
        await self.panel.apply(interaction, [(name, value)], opponent=self.opponent is not None)


class RequestButton(discord.ui.DynamicItem[discord.ui.Button], template=r"sp:req:(?P<qid>\d+)"):
    def __init__(self, request_id: int, label: str = "Roll"):
        super().__init__(discord.ui.Button(label=label[:80], style=discord.ButtonStyle.success, emoji="🎲",
                                           custom_id=f"sp:req:{request_id}"))
        self.request_id = request_id

    @classmethod
    async def from_custom_id(cls, interaction, item, match):
        return cls(int(match["qid"]))

    async def callback(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        from .sheet import parse_pool

        ctx = await context(interaction)
        req = await ctx.store.get_request(self.request_id)
        if req is None or req["used"]:
            raise UserError("That roll request was already used.")
        char = await ctx.store.get_character(req["character_id"])
        if char.owner_id != interaction.user.id and not (ctx.sg and char.owner_id is None):
            raise UserError(f"This request is for {char.sheet.roll_name}'s player.")
        _, _, attr, skill = parse_pool(req["pool"], char.sheet)
        state = PanelState(
            char_id=char.id, attribute=attr, skill=skill, difficulty=req["difficulty"],
            complication=req["complication"], hidden=bool(req["hidden"]), note=req["note"],
            request_id=req["id"], locked=True,
            opposed=(req["opposed_name"], req["opposed_pool"]) if req["opposed_pool"] else None,
        )
        if attr is None or skill is None:
            raise UserError("This request's pool needs an Attribute and a Skill or Path.")
        await open_panel(interaction, ctx, char, state)


class SGRollButton(discord.ui.DynamicItem[discord.ui.Button], template=r"sp:sgroll:(?P<rid>\d+)"):
    """Shows the SG what players don't see on a roll, and lets them undo its Consolation."""

    def __init__(self, roll_id: int):
        super().__init__(discord.ui.Button(label="SG", emoji="🔒", style=discord.ButtonStyle.secondary,
                                           custom_id=f"sp:sgroll:{roll_id}"))
        self.roll_id = roll_id

    @classmethod
    async def from_custom_id(cls, interaction, item, match):
        return cls(int(match["rid"]))

    async def callback(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        bot = interaction.client
        row = await bot.store.get_roll(self.roll_id)
        if row is None or not is_sg(interaction.user, bot.get_channel(row["game_channel_id"])):
            raise UserError("This button is for the SG.")
        text, can_undo = sg_roll_details(row)
        view = discord.utils.MISSING  # None makes discord.py raise an error after it sends the message
        if can_undo:
            view = discord.ui.View(timeout=PANEL_TIMEOUT)
            view.add_item(ConsolationUndo(self.roll_id))
        await interaction.response.send_message(text, view=view, ephemeral=True,
                                                allowed_mentions=discord.AllowedMentions.none())


def sg_roll_details(row) -> tuple[str, bool]:
    """The SG's private view of a roll. Returns the text and whether its Consolation can be undone."""
    payload = json.loads(row["payload"])
    can_undo = bool(payload.get("consolation")) and not payload.get("consolation_undone")
    return f"**{row['actor']}**\n" + render.sg_details(payload), can_undo


class ConsolationUndo(discord.ui.Button):
    def __init__(self, roll_id: int):
        super().__init__(label="Undo Consolation", style=discord.ButtonStyle.danger)
        self.roll_id = roll_id

    async def callback(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        bot = interaction.client
        store = bot.store
        row = await store.get_roll(self.roll_id)
        game = await store.get_game(row["game_channel_id"])
        if not is_sg(interaction.user, bot.get_channel(row["game_channel_id"])):
            raise UserError("Only the SG can undo Consolation.")
        payload = json.loads(row["payload"])
        amount = payload.get("consolation", 0)
        if not amount or payload.get("consolation_undone"):
            raise UserError("That Consolation was already undone.")
        session = await store.get_session(row["session_id"]) if row["session_id"] else None
        if session is None or not session.active:
            raise UserError("This roll's session has ended.")
        log_id = payload.get("consolation_log_id")
        entry = await store.get_log(log_id) if log_id else None
        delta = entry["delta"] if entry else amount
        if entry is None or not entry["undone"]:
            new, _ = await store.change_momentum(session, -delta, f"undo: {row['actor']}'s Consolation",
                                                 interaction.user.id, cap_applies=False)
            if entry:
                await store.mark_log_undone(log_id)
        else:
            new = (await store.get_session(session.id)).momentum
        payload["consolation_undone"] = True
        await store.update_roll(self.roll_id, payload=payload)
        await interaction.response.edit_message(content=f"Consolation undone. Momentum is now {new}.", view=None)
        await update_pin(bot, session)
        await refresh_roll_message(bot, self.roll_id)
        await record(bot, game, f"{interaction.user.display_name} undid {row['actor']}'s Consolation. Pool is now {new}.",
                     channel_id=row["channel_id"], character_id=row["character_id"])


class SGNoteButton(discord.ui.DynamicItem[discord.ui.Button], template=r"sp:sgnote:(?P<eid>\d+)"):
    """Shows the SG one saved event, such as which secret Gift a player used."""

    def __init__(self, event_id: int):
        super().__init__(discord.ui.Button(label="SG", emoji="🔒", style=discord.ButtonStyle.secondary,
                                           custom_id=f"sp:sgnote:{event_id}"))
        self.event_id = event_id

    @classmethod
    async def from_custom_id(cls, interaction, item, match):
        return cls(int(match["eid"]))

    async def callback(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        bot = interaction.client
        row = await bot.store.get_event(self.event_id)
        if row is None:
            raise UserError("This note is too old, so the bot no longer has it.")
        if not is_sg(interaction.user, bot.get_channel(row["game_channel_id"])):
            raise UserError("This button is for the SG.")
        await interaction.response.send_message(row["text"], ephemeral=True, allowed_mentions=discord.AllowedMentions.none())


class UndoLogButton(discord.ui.DynamicItem[discord.ui.Button], template=r"sp:undo:(?P<lid>\d+)"):
    def __init__(self, log_id: int):
        super().__init__(discord.ui.Button(label="Undo (SG)", style=discord.ButtonStyle.secondary, custom_id=f"sp:undo:{log_id}"))
        self.log_id = log_id

    @classmethod
    async def from_custom_id(cls, interaction, item, match):
        return cls(int(match["lid"]))

    async def callback(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        bot = interaction.client
        row = await bot.store.get_log(self.log_id)
        if row is None or row["undone"]:
            raise UserError("That change was already undone, or it's too old to undo.")
        session = await bot.store.get_session(row["session_id"])
        if not is_sg(interaction.user, bot.get_channel(session.game_channel_id)):
            raise UserError("Only the SG can undo Momentum changes.")
        await bot.store.change_momentum(session, -row["delta"], f"undo: {row['reason']}", interaction.user.id, cap_applies=False)
        await bot.store.mark_log_undone(self.log_id)
        await update_pin(bot, session)
        await interaction.response.edit_message(content=f"{interaction.message.content}\nUndone by {interaction.user.display_name}.", view=None)
        game = await bot.store.get_game(session.game_channel_id)
        await record(bot, game, f"{interaction.user.display_name} undid a Momentum change: {row['reason']} ({row['delta']:+d}).",
                     channel_id=session.thread_id)


class SnapshotUndoButton(discord.ui.DynamicItem[discord.ui.Button], template=r"sp:snap:(?P<sid>\d+)"):
    def __init__(self, snap_id: int):
        super().__init__(discord.ui.Button(label="Undo reset (SG)", style=discord.ButtonStyle.secondary, custom_id=f"sp:snap:{snap_id}"))
        self.snap_id = snap_id

    @classmethod
    async def from_custom_id(cls, interaction, item, match):
        return cls(int(match["sid"]))

    async def callback(self, interaction: discord.Interaction):
        await guarded(interaction, self._run(interaction))

    async def _run(self, interaction: discord.Interaction):
        bot = interaction.client
        row = await bot.store._one("SELECT session_id FROM snapshots WHERE id=?", (self.snap_id,))
        if row is None:
            raise UserError("That reset is too old to undo.")
        session = await bot.store.get_session(row["session_id"])
        if session is None or not is_sg(interaction.user, bot.get_channel(session.game_channel_id)):
            raise UserError("Only the SG can undo a reset.")
        restored = await bot.store.restore_snapshot(self.snap_id)
        if restored is None:
            raise UserError("That reset was already undone.")
        await update_pin(bot, restored)
        await interaction.response.edit_message(content=f"{interaction.message.content}\nUndone by {interaction.user.display_name}.", view=None)
        game = await bot.store.get_game(session.game_channel_id)
        await record(bot, game, f"{interaction.user.display_name} undid the session reset.", channel_id=session.thread_id)


class ArchiveButton(discord.ui.DynamicItem[discord.ui.Button], template=r"sp:archive:(?P<tid>\d+)"):
    def __init__(self, thread_id: int):
        super().__init__(discord.ui.Button(label="Archive thread", style=discord.ButtonStyle.secondary, custom_id=f"sp:archive:{thread_id}"))
        self.thread_id = thread_id

    @classmethod
    async def from_custom_id(cls, interaction, item, match):
        return cls(int(match["tid"]))

    async def callback(self, interaction: discord.Interaction):
        thread = interaction.client.get_channel(self.thread_id)
        if not isinstance(thread, discord.Thread) or not is_sg(interaction.user, thread.parent):
            await say(interaction, "Only the SG can archive this thread.")
            return
        await interaction.response.edit_message(view=None)
        try:
            await thread.edit(archived=True)
        except discord.HTTPException:
            await say(interaction, "Discord didn't let the bot archive this thread. It needs Manage Threads.")


DYNAMIC_ITEMS = [VoteButton, SpendButton, RerollButton, AddBonusButton, RequestButton, UndoLogButton, SnapshotUndoButton, ArchiveButton,
                 SGRollButton, SGNoteButton]
