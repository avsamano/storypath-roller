"""The two home panels: /character for players and /sg for the Storyguide.

Each is one private message. Its screens swap in place, every screen past the first has a Back button, and rows
hold at most three buttons so they're easy to tap on a phone. Results that the table should see post publicly.
"""
from __future__ import annotations

import asyncio
import datetime as dt
import io
import json
from importlib import resources as pkg

import discord

from . import animation, momentum as M
from .core import (
    Ctx, UserError, add_momentum, context, describe_resources, injury_penalty, record, settle_vote, trait_label,
    update_pin,
)
from .db import STATUSES, Character, Resources, Session
from .dice import RollResult
from .panels import (
    Button, Panel, SpendPanel, TextModal, _select, initiative, open_initiative_panel, open_request_panel,
    open_sg_roll_picker,
)
from .permissions import campaign_channel, is_sg
from .render import outcome_line
from .sheet import INJURY_PENALTY, SheetError, display, norm, parse, public_view, remove_setups
from .ui import PanelHost, PanelState, SGNoteButton, guarded, open_panel

WIKI_URL = "https://github.com/avsamano/storypath-roller/wiki/Character-Template"
AI_PROMPT = (
    "Fill in this Storypath Roller character template from my character sheet. Keep the template's format exactly. "
    "Use only numbers and text from my sheet. Leave a field blank if my sheet doesn't say. Mark secret: true on "
    "anything my sheet marks as player knowledge or secret. List anything you weren't sure about at the end, "
    "outside the file."
)
LEVELS = ["bruised", "injured", "maimed"]
NO_MENTIONS = discord.AllowedMentions.none()


# Sheets

def template_text() -> str:
    return pkg.files("storypath_roller").joinpath("data/character-template.yaml").read_text(encoding="utf-8")


def template_message() -> tuple[str, discord.File]:
    text = (
        "**Character template**\n"
        "1. Download the attached file and open it in any text editor.\n"
        "2. Copy your sheet's numbers and names into it. Only the name, Attributes, and Skills are required.\n"
        "3. Run `/character` and press **Import Sheet** to upload it.\n\n"
        f"The full guide is on the wiki: <{WIKI_URL}>\n\n"
        "**Let an AI fill it in.** Give an AI assistant your character sheet, this template, and this prompt:\n"
        f"```\n{AI_PROMPT}\n```\n"
        "Check its list of unsure items before you import."
    )
    return text, discord.File(io.BytesIO(template_text().encode()), filename="character-template.yaml")


def sheet_embed(char, include_secret: bool, res=None) -> discord.Embed:
    sheet = char.sheet
    data = public_view(sheet, include_secret)
    e = discord.Embed(title=sheet.name, description=sheet.concept or None, color=discord.Color.dark_teal())
    if sheet.image:
        e.set_thumbnail(url=sheet.image)
    a = sheet.attributes
    e.add_field(name="Mental", value=f"Intellect {a['intellect']}\nCunning {a['cunning']}\nResolve {a['resolve']}")
    e.add_field(name="Physical", value=f"Might {a['might']}\nDexterity {a['dexterity']}\nStamina {a['stamina']}")
    e.add_field(name="Social", value=f"Presence {a['presence']}\nManipulation {a['manipulation']}\nComposure {a['composure']}")
    skills = [f"{display(k)} {v}" for k, v in sheet.skills.items() if v]
    e.add_field(name="Skills", value=", ".join(skills) or "None", inline=False)
    specs = [f"{s['name']} ({display(norm(s['skill']))})" for s in data.get("specialties") or [] if s.get("name")]
    if specs:
        e.add_field(name="Specialties", value=", ".join(specs), inline=False)
    paths = [f"{p['name']} {p.get('rating', 1)}" for p in data.get("paths") or [] if p.get("name")]
    if paths:
        e.add_field(name="Paths", value=", ".join(paths), inline=False)
    edges = [f"{x['name']} {x.get('dots', '')}".strip() for x in data.get("edges") or [] if x.get("name")]
    if edges:
        e.add_field(name="Edges", value=", ".join(edges), inline=False)
    gifts = [g["name"] for g in data.get("gifts") or [] if g.get("name")]
    if gifts:
        e.add_field(name="Gifts", value=", ".join(gifts), inline=False)
    f = sheet.facets
    e.add_field(name="Facets", value=f"Destructive {f['destructive']}, Intuitive {f['intuitive']}, "
                                     f"Reflective {f['reflective']}", inline=False)
    if res is not None:
        e.add_field(name="Current", value=describe_resources(char, res), inline=False)
    asp = [x.get("text") for x in data.get("aspirations") or [] if x.get("text")]
    if asp:
        e.add_field(name="Aspirations", value="\n".join(f"• {x}" for x in asp), inline=False)
    e.add_field(name="Player", value=f"<@{char.owner_id}>" if char.owner_id else "NPC", inline=True)
    e.set_footer(text=f"Status: {char.status} · Target number {sheet.target}")
    return e


async def read_upload(attachment: discord.Attachment):
    """Read and check an uploaded sheet. Returns (sheet, text)."""
    if attachment.size > 100_000:
        raise UserError("That file is too big for a character sheet.")
    raw = await attachment.read()
    try:
        text = raw.decode("utf-8-sig")
    except UnicodeDecodeError:
        raise UserError("The file needs to be plain text, like the template.")
    try:
        return parse(text), text
    except SheetError as err:
        listing = "\n".join(f"• {p}" for p in err.problems[:20])
        raise UserError(f"The sheet has problems to fix:\n{listing}")


class UploadModal(discord.ui.Modal):
    """A pop-up with a drop area for a sheet file."""

    def __init__(self, title: str, on_file):
        super().__init__(title=title)
        self.upload = discord.ui.FileUpload(required=True, max_values=1)
        self.add_item(discord.ui.Label(text="Character sheet (.yaml or .txt)", component=self.upload,
                                       description="Your filled-in template"))
        self.on_file = on_file

    async def on_submit(self, interaction: discord.Interaction):
        if not self.upload.values:
            await guarded(interaction, _raise("Attach your sheet file."))
            return
        await guarded(interaction, self.on_file(interaction, self.upload.values[0]))


async def _raise(text):
    raise UserError(text)


def health(char: Character, res: Resources) -> str:
    if res.taken_out:
        return "**Taken Out**"
    pen = injury_penalty(res)
    if pen is None:
        return "Unhurt"
    return f"{pen[1]} (+{pen[0]} Complication)"


def status_text(char: Character) -> str:
    text = char.status.title() if char.status != "npc" else "NPC"
    if char.status == "away" and char.away_until:
        text += f", back {char.away_until}"
    return text


async def show_screen(interaction: discord.Interaction, view) -> None:
    """Put a screen in the panel's message, whether or not this click has been answered yet."""
    view.host.active = view
    if interaction.response.is_done():
        await interaction.edit_original_response(content=None, embed=view.embed(), view=view, attachments=[])
    else:
        await interaction.response.edit_message(content=None, embed=view.embed(), view=view, attachments=[])


async def public(interaction: discord.Interaction, text: str, **kwargs) -> discord.Message | None:
    """Post where the panel was opened, for everyone to see."""
    try:
        return await interaction.channel.send(text, allowed_mentions=NO_MENTIONS, **kwargs)
    except discord.HTTPException:
        return None


# Character actions, shared by both panels

async def spend_inspiration(interaction, ctx: Ctx, char: Character, amount: int, reason: str) -> str:
    char = await ctx.store.get_character(char.id)  # the panel's copy may be out of date
    res = await ctx.store.resources(char, ctx.session)
    if res.inspiration < amount:
        raise UserError(f"{char.sheet.roll_name} has {res.inspiration} Inspiration.")
    res.inspiration -= amount
    await ctx.store.save_resources(res)
    tag = " [practice]" if ctx.session is None or ctx.session.practice else ""
    await public(interaction, f"{char.sheet.roll_name} spends {amount} Inspiration: {reason}. {res.inspiration} left.{tag}")
    await record(ctx, ctx.game, f"{char.name} spent {amount} Inspiration: {reason}. {res.inspiration} left.{tag}",
                 character_id=char.id)
    return f"Spent {amount} Inspiration."


async def use_gift(interaction, ctx: Ctx, char: Character, gift_name: str) -> str:
    char = await ctx.store.get_character(char.id)  # the panel's copy may be out of date
    g = char.sheet.gift(gift_name)
    if g is None:
        raise UserError(f"{gift_name} isn't one of {char.sheet.roll_name}'s Gifts.")
    res = await ctx.store.resources(char, ctx.session)
    if res.inspiration < g.cost:
        raise UserError(f"{g.name} costs {g.cost} Inspiration, and {char.sheet.roll_name} has {res.inspiration}.")
    res.inspiration -= g.cost
    await ctx.store.save_resources(res)
    cost_note = f" ({g.cost} Inspiration, {res.inspiration} left)" if g.cost else ""
    text = f"✨ {char.sheet.roll_name} uses {'a secret Gift' if g.secret else g.name}{cost_note}."
    if not g.secret and g.effect:
        text += f"\n> {g.effect}"
    event = await record(ctx, ctx.game, f"{char.name} used {g.name}{' (secret)' if g.secret else ''}{cost_note}.",
                         character_id=char.id)
    extra = {}
    if g.secret:
        view = discord.ui.View(timeout=None)
        view.add_item(SGNoteButton(event))
        extra["view"] = view
    await public(interaction, text, **extra)
    return f"Used {g.name}."


async def take_injury(interaction, ctx: Ctx, char: Character, level: str) -> str:
    char = await ctx.store.get_character(char.id)  # the panel's copy may be out of date
    res = await ctx.store.resources(char, ctx.session)
    name = char.sheet.roll_name
    open_boxes = list(char.sheet.injury_track())
    for filled in res.injuries:
        if filled in open_boxes:
            open_boxes.remove(filled)
    if level == "taken_out" or not open_boxes:
        if res.taken_out:
            raise UserError(f"{name} is already Taken Out.")
        res.taken_out = True
        await ctx.store.save_resources(res)
        text = f"💥 {name} is **Taken Out**."
        view = None
        if ctx.session:
            new, log_id = await add_momentum(ctx.bot, ctx.game, ctx.session, M.TAKEN_OUT_MOMENTUM, f"{name} Taken Out", None)
            text += f" The group gains {M.TAKEN_OUT_MOMENTUM} Momentum (now {new})."
            if log_id:
                from .ui import UndoLogButton

                view = discord.ui.View(timeout=None)
                view.add_item(UndoLogButton(log_id))
        await public(interaction, text, view=view)
        await record(ctx, ctx.game, f"{char.name} was Taken Out.", character_id=char.id)
        return f"{name} is Taken Out."
    if level not in open_boxes:
        left = ", ".join(sorted(set(b.title() for b in open_boxes)))
        raise UserError(f"{name} has no open {level.title()} box. Open boxes: {left}.")
    res.injuries.append(level)
    await ctx.store.save_resources(res)
    pen = INJURY_PENALTY[level]
    await public(interaction, f"🩸 {name} takes an {level.title()} Condition (+{pen} Complication on related actions).")
    await record(ctx, ctx.game, f"{char.name} took an {level.title()} Condition.", character_id=char.id)
    return f"Took an {level.title()} Condition."


async def heal_injury(interaction, ctx: Ctx, char: Character, level: str) -> str:
    char = await ctx.store.get_character(char.id)  # the panel's copy may be out of date
    res = await ctx.store.resources(char, ctx.session)
    name = char.sheet.roll_name
    if level == "taken_out":
        if not res.taken_out:
            raise UserError(f"{name} isn't Taken Out.")
        res.taken_out = False
        label = "recovers from being Taken Out"
    else:
        if level not in res.injuries:
            raise UserError(f"{name} has no {level.title()} Condition.")
        res.injuries.remove(level)
        res.taken_out = False
        label = f"heals an {level.title()} Condition"
    await ctx.store.save_resources(res)
    await public(interaction, f"{name} {label}.")
    await record(ctx, ctx.game, f"{char.name} {label}.", character_id=char.id)
    return f"{name} {label}."


# /character

class CharacterPanel(Panel):
    """A player's home panel. The SG opens the same panel for any character from /sg Players."""

    def __init__(self, ctx: Ctx, chars: list[Character], char: Character | None, res: Resources | None,
                 host: PanelHost | None = None, back=None, sg_mode: bool = False):
        super().__init__(ctx, host, back)
        self.chars = chars
        self.char = char
        self.res = res
        self.sg_mode = sg_mode
        self.screen = "home"
        self.note: str | None = None
        self.preview = None  # (sheet, text) waiting for confirmation
        self.setup_pick: str | None = None  # a saved roll setup picked for removal
        self.history: list[str] = []
        self.rebuild()

    # Navigation

    async def go(self, interaction, screen: str, note: str | None = None):
        self.screen = screen
        self.note = note
        await self.reload(interaction)

    async def freshen(self, interaction) -> None:
        """Read the game, session, and character again. They may have changed since this panel was last shown."""
        ctx = await context(interaction)
        self.ctx = ctx
        if self.char is not None:
            self.char = await ctx.store.get_character(self.char.id)
            self.res = await ctx.store.resources(self.char, ctx.session)

    async def reload(self, interaction):
        await self.freshen(interaction)
        self.rebuild()
        await show_screen(interaction, self)

    async def home(self, interaction, note: str | None = None):
        """Back target for screens opened from here, like the roll panel."""
        self.host.active = self
        await self.go(interaction, "home", note)

    def act(self, action, done_screen: str | None = None):
        """Run an action that returns a note, then show the panel again with that note."""
        async def run(interaction):
            await self.freshen(interaction)
            note = await action(interaction)
            await self.go(interaction, done_screen or self.screen, note)
        return run

    # Display

    def embed(self) -> discord.Embed:
        if self.char is None:
            e = discord.Embed(title="No character yet", color=discord.Color.dark_teal(), description=(
                "You don't have a character in this game yet.\n\n"
                "**1.** Press **Get Template** for the blank file and instructions.\n"
                "**2.** Fill it in from your sheet, by hand or with an AI.\n"
                "**3.** Press **Import Sheet** and upload it."))
            if self.note:
                e.description = f"✓ {self.note}\n\n" + e.description
            return e
        char, res, sheet = self.char, self.res, self.char.sheet
        lines = []
        if self.note:
            lines += [f"✓ {self.note}", ""]
        if self.screen == "view":
            e = sheet_embed(char, include_secret=True, res=res)
            if self.note:
                e.description = f"✓ {self.note}\n\n" + (e.description or "")
            return e
        if self.screen == "preview":
            new_sheet, _ = self.preview
            e = sheet_embed(type("Preview", (), {"sheet": new_sheet, "owner_id": char.owner_id,
                                                 "status": char.status})(), True)
            note = [f"This replaces {char.name}'s sheet. Current Inspiration, injuries, and roll history stay."]
            note += [f"Note: {w}" for w in new_sheet.warnings]
            e.description = "\n".join(note)
            return e
        lines += [f"**Status**: {status_text(char)}",
                  f"**Inspiration**: {res.inspiration} of {sheet.inspiration}",
                  f"**Health**: {health(char, res)}"]
        if self.ctx.session:
            lines.append(f"**Momentum**: {self.ctx.session.momentum} in this session's pool")
        else:
            lines.append("**Momentum**: no session in this thread")
        if self.screen == "inspiration":
            gifts = [f"{g.name} ({g.cost} Inspiration)" if g.cost else f"{g.name} (free)" for g in sheet.gifts]
            lines += ["", "**Gifts**: " + (", ".join(gifts) if gifts else "none"),
                      "Spend covers Dramatic Editing, Talented Defense, and anything else."]
        elif self.screen == "injuries":
            lines += ["", describe_resources(char, res).split("\n", 1)[1]]
        elif self.screen == "history":
            lines += ["", "**Recent rolls**"] + (self.history or ["No rolls yet."])
        elif self.screen == "setups":
            lines += ["", "**Saved roll setups**"]
            for q in sheet.quick_rolls:
                parts = [f"{display(q.attribute)} + {trait_label(q.skill, sheet)}"] + [f"+{b}" for b in q.bonuses]
                lines.append(f"• **{q.name}**: {', '.join(parts)}" + (f". *{q.note}*" if q.note else ""))
            if not sheet.quick_rolls:
                lines.append("None yet.")
            lines += ["", "To add one, open **Roll**, pick the Attribute, Skill, bonuses, and note, "
                          "then press **Save Roll Setup**. The dice are rolled fresh every time."]
        e = discord.Embed(title=sheet.name, description="\n".join(lines), color=discord.Color.dark_teal())
        if sheet.image:
            e.set_thumbnail(url=sheet.image)
        return e

    def rebuild(self) -> None:
        self.clear_items()
        if self.char is None:
            self.add_item(Button("Import Sheet", self._import, 0, style=discord.ButtonStyle.success))
            self.add_item(Button("Get Template", self._template, 0))
            if self.back is not None:
                self.add_item(self.cancel_button(0))
            return
        getattr(self, f"_screen_{self.screen}")()

    def _back_home(self, row: int) -> None:
        self.add_item(Button("◂ Back", lambda i: self.go(i, "home"), row, style=discord.ButtonStyle.primary))

    def _screen_home(self) -> None:
        row = 0
        if len(self.chars) > 1:
            self.add_item(_select("Switch character", [(c.sheet.roll_name, str(c.id)) for c in self.chars],
                                  str(self.char.id), 0, self._switch))
            row = 1
        self.add_item(Button("🎲 Roll", self._roll, row, style=discord.ButtonStyle.success))
        self.add_item(Button("Inspiration", lambda i: self.go(i, "inspiration"), row))
        self.add_item(Button("Injuries", lambda i: self.go(i, "injuries"), row))
        if self.sg_mode:
            self.add_item(Button("Sheet", lambda i: self.go(i, "sheet"), row + 1))
            self.add_item(self.cancel_button(row + 1))
            return
        self.add_item(Button("Momentum", self._momentum, row + 1, disabled=self.ctx.session is None))
        self.add_item(Button("Sheet", lambda i: self.go(i, "sheet"), row + 1))
        self.add_item(Button("More", lambda i: self.go(i, "more"), row + 1))

    def _screen_inspiration(self) -> None:
        gifts = self.char.sheet.gifts[:25]
        if gifts:
            self.add_item(_select("Use a Gift", [(f"{g.name} · {g.cost} Inspiration" if g.cost else f"{g.name} · free",
                                                  g.name) for g in gifts], None, 0, self._gift))
        self.add_item(Button("Spend", self._spend, 1))
        if self.sg_mode:
            self.add_item(Button("Set", self._set_inspiration, 1))
        self._back_home(1)

    def _screen_injuries(self) -> None:
        res = self.res
        open_boxes = list(self.char.sheet.injury_track())
        for filled in res.injuries:
            if filled in open_boxes:
                open_boxes.remove(filled)
        take = [(f"{lvl.title()} (+{INJURY_PENALTY[lvl]})", lvl) for lvl in LEVELS if lvl in open_boxes]
        if not res.taken_out:
            take.append(("Taken Out", "taken_out"))
        heal = [(lvl.title(), lvl) for lvl in LEVELS if lvl in res.injuries]
        if res.taken_out:
            heal.append(("Recover from Taken Out", "taken_out"))
        row = 0
        if take:
            self.add_item(_select("Take a Condition", take, None, row,
                                  lambda i, v: self.act(lambda inter: take_injury(inter, self.ctx, self.char, v))(i)))
            row += 1
        if heal:
            self.add_item(_select("Heal a Condition", heal, None, row,
                                  lambda i, v: self.act(lambda inter: heal_injury(inter, self.ctx, self.char, v))(i)))
            row += 1
        self._back_home(row)

    def _screen_sheet(self) -> None:
        self.add_item(Button("View Full Sheet", lambda i: self.go(i, "view"), 0))
        self.add_item(Button("Download", self._download, 0))
        self.add_item(Button("Get Template", self._template, 0))
        self.add_item(Button("Replace Sheet", self._replace, 1))
        self.add_item(Button("Roll Setups", self._setups, 1))
        self._back_home(1)

    def _screen_setups(self) -> None:
        setups = self.char.sheet.quick_rolls
        row = 0
        if setups:
            names = [(q.name, q.name) for q in setups]

            async def pick(interaction, value):
                self.setup_pick = value
                await self.reload(interaction)
            self.add_item(_select("Pick a setup to remove", names, self.setup_pick, row, pick))
            row += 1
            self.add_item(Button("Remove Setup", self._remove_setup, row, style=discord.ButtonStyle.danger,
                                 disabled=self.setup_pick is None))
        self.add_item(Button("◂ Back", lambda i: self.go(i, "sheet"), row, style=discord.ButtonStyle.primary))

    def _screen_view(self) -> None:
        self.add_item(Button("◂ Back", lambda i: self.go(i, "sheet"), 0, style=discord.ButtonStyle.primary))

    def _screen_preview(self) -> None:
        self.add_item(Button("Confirm Replace", self._confirm_replace, 0, style=discord.ButtonStyle.success))
        self.add_item(Button("◂ Back", lambda i: self.go(i, "sheet"), 0, style=discord.ButtonStyle.primary))

    def _screen_more(self) -> None:
        self.add_item(Button("Initiative", self._initiative, 0))
        self.add_item(Button("Roll History", self._history, 0))
        if self.char.status == "away":
            self.add_item(Button("I'm Back", self.act(self._back_from_away), 0))
        else:
            self.add_item(Button("Going Away", self._away, 0, disabled=self.char.status != "active"))
        self._back_home(1)

    def _screen_history(self) -> None:
        self.add_item(Button("◂ Back", lambda i: self.go(i, "more"), 0, style=discord.ButtonStyle.primary))

    # Actions

    async def _switch(self, interaction, value):
        self.char = next(c for c in self.chars if c.id == int(value))
        await self.go(interaction, "home")

    async def _roll(self, interaction):
        ctx = await context(interaction)
        char = await ctx.store.get_character(self.char.id)
        if not self.sg_mode and char.status != "active":
            raise UserError(f"{char.sheet.roll_name} is {char.status} and can't roll.")
        await open_panel(interaction, ctx, char, PanelState(char_id=char.id), host=self.host, back=self.home)

    async def _momentum(self, interaction):
        ctx = await context(interaction)
        if ctx.session is None:
            raise UserError("Momentum only exists in a session thread.")
        panel = SpendPanel(ctx, self.char, host=self.host, back=self.home)
        if panel.limit() < 1:
            raise UserError(f"The pool has {ctx.session.momentum} Momentum, which is too little to spend.")
        await interaction.response.edit_message(content=None, embed=panel.embed(), view=panel)

    async def _gift(self, interaction, value):
        await self.act(lambda i: use_gift(i, self.ctx, self.char, value))(interaction)

    async def _spend(self, interaction):
        async def done(inter, values):
            amount = values["amount"]
            if not amount.isdigit() or not 0 < int(amount) <= 10:
                raise UserError("Spend 1 to 10 Inspiration.")
            await self.act(lambda i: spend_inspiration(i, self.ctx, self.char, int(amount),
                                                       values["reason"] or "Inspiration"))(inter)
        await interaction.response.send_modal(TextModal("Spend Inspiration", [
            ("amount", "Amount", "1", True, 2),
            ("reason", "What it's for", "", True, 150)], done))

    async def _set_inspiration(self, interaction):
        async def done(inter, values):
            value = values["value"]
            if not value.isdigit():
                raise UserError("Inspiration needs to be a number.")

            async def run(i):
                res = await self.ctx.store.resources(self.char, self.ctx.session)
                old = res.inspiration
                res.inspiration = min(int(value), self.char.sheet.inspiration)
                await self.ctx.store.save_resources(res)
                await record(self.ctx, self.ctx.game, f"{self.ctx.user.display_name} set {self.char.name}'s "
                             f"Inspiration to {res.inspiration} (was {old}).", character_id=self.char.id)
                return f"Inspiration is now {res.inspiration}."
            await self.act(run)(inter)
        await interaction.response.send_modal(TextModal("Set Inspiration", [
            ("value", f"Current Inspiration (max {self.char.sheet.inspiration})", str(self.res.inspiration), True, 2)],
            done))

    async def _download(self, interaction):
        await self.freshen(interaction)
        file = discord.File(io.BytesIO(self.char.sheet_yaml.encode()), filename=norm(self.char.name) + ".yaml")
        await interaction.response.send_message(
            f"{self.char.name}'s current sheet. Edit it and upload it with Replace Sheet.", file=file, ephemeral=True)

    async def _template(self, interaction):
        text, file = template_message()
        await interaction.response.send_message(text, file=file, ephemeral=True)

    async def _import(self, interaction):
        async def got(inter, attachment):
            sheet, text = await read_upload(attachment)
            ctx = await context(inter)
            owner_id = ctx.user.id
            char, replaced = await ctx.store.save_character(ctx.game.channel_id, owner_id, sheet, text)
            verb = "updated" if replaced else "imported"
            note = f"📄 {ctx.user.mention} {verb} {char.name}'s sheet."
            await public(inter, note)
            await record(ctx, ctx.game, note.removeprefix("📄 "), character_id=char.id)
            self.chars = [c for c in await ctx.store.owned(ctx.game.channel_id, ctx.user.id)
                          if c.status not in ("dead", "retired")]
            self.char = char
            warnings = " ".join(sheet.warnings)
            await self.go(inter, "home", f"Imported {char.name}." + (f" Note: {warnings}" if warnings else ""))
        await interaction.response.send_modal(UploadModal("Import your character", got))

    async def _replace(self, interaction):
        async def got(inter, attachment):
            self.preview = await read_upload(attachment)
            await self.go(inter, "preview")
        await interaction.response.send_modal(UploadModal(f"Replace {self.char.name}'s sheet"[:45], got))

    async def _setups(self, interaction):
        self.setup_pick = None
        await self.go(interaction, "setups")

    async def _remove_setup(self, interaction):
        name = self.setup_pick
        ctx = await context(interaction)
        char = await ctx.store.get_character(self.char.id)
        try:
            text, _ = remove_setups(char.sheet_yaml, [name])
        except SheetError as exc:
            raise UserError(" ".join(exc.problems)) from None
        await ctx.store.update_sheet_yaml(char.id, text)
        self.setup_pick = None
        await self.go(interaction, "setups", f"Removed roll setup: {name}.")

    async def _confirm_replace(self, interaction):
        sheet, text = self.preview
        ctx = await context(interaction)
        await ctx.store.update_sheet_yaml(self.char.id, text, sheet.name)
        note = f"📄 {ctx.user.mention} replaced {sheet.name}'s sheet."
        await public(interaction, note)
        await record(ctx, ctx.game, note.removeprefix("📄 "), character_id=self.char.id)
        self.preview = None
        await self.go(interaction, "home", "Sheet replaced.")

    async def _initiative(self, interaction):
        await self.freshen(interaction)
        ticks, pool, detail, chains = initiative(self.char.sheet)
        await interaction.response.edit_message(content="Rolling initiative…", embed=None, view=None)
        file = None
        if self.ctx.game.animate:
            try:
                data, name = await asyncio.to_thread(animation.render, chains, target=self.char.sheet.target)
                file = discord.File(io.BytesIO(data), filename=name)
            except Exception:
                file = None
        await public(interaction, f"🎲 {self.char.sheet.roll_name} initiative: **{ticks}** ({detail})",
                     **({"file": file} if file else {}))
        await self.go(interaction, self.screen, f"Initiative {ticks}.")

    async def _history(self, interaction):
        await self.freshen(interaction)
        rows = await self.ctx.store.roll_history(self.char.id, True, 10)
        lines = []
        for r in rows:
            payload = json.loads(r["payload"])
            result = RollResult.from_dict(payload["result"])
            status = payload.get("momentum_status")
            when = f"<t:{int(r['created_at'])}:d>"
            out = outcome_line(result.outcome(status == "passed"), result.spec.difficulty_hidden and not self.ctx.sg)
            tag = " [practice]" if r["practice"] else ""
            link = (f" [link](https://discord.com/channels/{interaction.guild.id}/{r['channel_id']}/{r['message_id']})"
                    if r["message_id"] else "")
            lines.append(f"{when}{tag} {result.spec.label}: {out}{link}")
        self.history = lines
        await self.go(interaction, "history")

    async def _away(self, interaction):
        async def done(inter, values):
            until = values["until"] or None
            if until:
                try:
                    dt.date.fromisoformat(until)
                except ValueError:
                    raise UserError("Write the date as year-month-day, like 2026-12-28.")

            async def run(i):
                await self.ctx.store.set_status(self.char.id, "away", until)
                text = f"{self.char.name} is away" + (f" until {until}." if until else ".")
                await public(i, f"📋 {text}")
                await record(self.ctx, self.ctx.game, text, character_id=self.char.id)
                return text
            await self.act(run, "home")(inter)
        await interaction.response.send_modal(TextModal("Going away", [
            ("until", "Back on (optional, like 2026-12-28)", "", False, 10)], done))

    async def _back_from_away(self, interaction) -> str:
        await self.ctx.store.set_status(self.char.id, "active")
        await public(interaction, f"📋 {self.char.name} is back and active.")
        await record(self.ctx, self.ctx.game, f"{self.char.name} is back.", character_id=self.char.id)
        return "Welcome back."


async def open_character(interaction: discord.Interaction) -> None:
    ctx = await context(interaction)
    chars = [c for c in await ctx.store.owned(ctx.game.channel_id, ctx.user.id) if c.status not in ("dead", "retired")]
    chars.sort(key=lambda c: (c.status != "active", c.sheet.roll_name))
    char = chars[0] if chars else None
    res = await ctx.store.resources(char, ctx.session) if char else None
    panel = CharacterPanel(ctx, chars, char, res)
    await interaction.response.send_message(embed=panel.embed(), view=panel, ephemeral=True)


# /sg

def running(ctx: Ctx) -> Session:
    """The thread's session, for buttons that need one. It may have ended since the panel was shown."""
    if ctx.session is None:
        raise UserError("This thread's session has ended.")
    return ctx.session


class SGPanel(Panel):
    def __init__(self, ctx: Ctx | None, campaign, sg: bool, interaction: discord.Interaction):
        super().__init__(ctx or _bare_ctx(interaction, campaign, sg))
        self.campaign = campaign
        self.screen = "home" if ctx else "setup"
        self.note: str | None = None
        self.summary: list[str] = []
        self.roster: list[Character] = []
        self.player: Character | None = None
        self.log_filter: int | None = None
        self.log_lines: list[str] = []
        self.start = {"kind": "canon", "momentum": None, "refill": True}
        self.import_owner: int | None = None
        self.reset_lines: list[str] = []
        self.end_lines: list[str] = []
        self.rebuild()

    # Navigation

    async def go(self, interaction, screen: str, note: str | None = None):
        if screen in ("reset", "end"):
            await self.prepare(interaction, screen)
        self.screen = screen
        self.note = note
        self.host.active = self
        await self.load(interaction)
        self.rebuild()
        await show_screen(interaction, self)

    async def home(self, interaction, note: str | None = None):
        await self.go(interaction, "home", note)

    async def back_to_player(self, interaction, note: str | None = None):
        await self.go(interaction, "player", note)

    async def load(self, interaction) -> None:
        """Refresh what the summary card and the current screen show."""
        if self.screen == "setup":
            return
        ctx = await context(interaction)
        self.ctx = ctx
        store = ctx.store
        self.roster = await store.characters(ctx.game.channel_id)
        self.roster.sort(key=lambda c: (STATUSES.index(c.status), c.sheet.roll_name))
        if self.player:
            self.player = await store.get_character(self.player.id)
        lines = []
        in_thread = isinstance(ctx.channel, discord.Thread)
        session = ctx.session
        if session:
            kind = "Practice session" if session.practice else "Canon session"
            players = await store.counted_players(session)
            lines.append(f"**Session**: {kind}")
            lines.append(f"**Momentum**: {session.momentum} of {M.cap(players)}")
        elif in_thread:
            lines.append("**Session**: none in this thread")
        else:
            lines.append("**Session**: open /sg in a thread to run one")
        active = [c.sheet.roll_name for c in self.roster if c.status == "active"]
        away = [c.sheet.roll_name for c in self.roster if c.status == "away"]
        lines.append("**Players**: " + (", ".join(active) or "none yet"))
        if away:
            lines.append("**Away**: " + ", ".join(away))
        waiting = []
        if session:
            votes = len(await store.open_votes(session.id))
            if votes:
                waiting.append(f"{votes} Momentum vote{'s' if votes != 1 else ''}")
        requests = await store.open_requests(ctx.channel.id)
        if requests:
            waiting.append(f"{requests} roll request{'s' if requests != 1 else ''} not rolled yet")
        lines.append("**Waiting**: " + (", ".join(waiting) or "nothing"))
        self.summary = lines

    def act(self, action, done_screen: str | None = None):
        async def run(interaction):
            note = await action(interaction)
            await self.go(interaction, done_screen or self.screen, note)
        return run

    # Display

    def embed(self) -> discord.Embed:
        title = {"setup": "Set up a game", "session": "Session", "start": "Start a session", "cast": "Session cast",
                 "reset": "Reset the session", "end": "End the session", "rolls": "Rolls", "momentum": "Momentum",
                 "players": "Players", "player": "Player", "import": "Import a sheet", "settings": "Settings",
                 "log": "Game history"}.get(self.screen, "Storyguide")
        lines = []
        if self.note:
            lines += [f"✓ {self.note}", ""]
        body = getattr(self, f"_text_{self.screen}", None)
        lines += body() if body else self.summary
        return discord.Embed(title=title, description="\n".join(lines)[:4000], color=discord.Color.dark_gold())

    def rebuild(self) -> None:
        self.clear_items()
        getattr(self, f"_screen_{self.screen}")()

    def _back(self, row: int, to: str = "home") -> None:
        self.add_item(Button("◂ Back", lambda i: self.go(i, to), row, style=discord.ButtonStyle.primary))

    # Setup

    def _text_setup(self):
        return [f"{self.campaign.mention if self.campaign else 'This channel'} has no game yet.",
                "Setting one up makes this channel a campaign. Threads under it become session threads."]

    def _screen_setup(self):
        self.add_item(Button("Set Up Game", self._setup, 0, style=discord.ButtonStyle.success))

    async def _setup(self, interaction):
        campaign = campaign_channel(interaction.channel)
        if campaign is None or not is_sg(interaction.user, campaign):
            raise UserError("Only this channel's SG can set up a game here.")
        await interaction.client.store.setup_game(campaign.id, interaction.guild.id, None)
        await self.go(interaction, "home", "Game ready. Players can now run /character to import their sheets.")

    # Home

    def _screen_home(self):
        in_session = self.ctx.session is not None
        self.add_item(Button("Session", lambda i: self.go(i, "session"), 0))
        self.add_item(Button("Rolls", lambda i: self.go(i, "rolls"), 0))
        self.add_item(Button("Initiative", self._initiative, 0, disabled=not in_session))
        self.add_item(Button("Momentum", lambda i: self.go(i, "momentum"), 1, disabled=not in_session))
        self.add_item(Button("Players", lambda i: self.go(i, "players"), 1))
        self.add_item(Button("Settings", lambda i: self.go(i, "settings"), 1))

    async def _initiative(self, interaction):
        ctx = await context(interaction)
        await open_initiative_panel(interaction, ctx, host=self.host, back=self.home)

    # Session

    def _text_session(self):
        if not isinstance(self.ctx.channel, discord.Thread):
            return ["Sessions run in threads. Open a thread under this channel and run /sg there."]
        return self.summary

    def _screen_session(self):
        if not isinstance(self.ctx.channel, discord.Thread):
            self._back(0)
            return
        if self.ctx.session is None:
            self.add_item(Button("Start ▸", lambda i: self.go(i, "start"), 0, style=discord.ButtonStyle.success))
            self._back(0)
            return
        self.add_item(Button("New Scene", self._scene, 0))
        self.add_item(Button("Cast", lambda i: self.go(i, "cast"), 0))
        self.add_item(Button("Reset", lambda i: self.go(i, "reset"), 0))
        self.add_item(Button("End", lambda i: self.go(i, "end"), 1, style=discord.ButtonStyle.danger))
        self._back(1)

    def _text_start(self):
        s = self.start
        active = [c for c in self.roster if c.status == "active"]
        fresh = len({c.owner_id for c in active if c.owner_id})
        pool = s["momentum"] if s["momentum"] is not None else fresh
        return [
            f"**Type**: {'Practice' if s['kind'] == 'practice' else 'Canon'}"
            + (". Changes to characters stay in this thread." if s["kind"] == "practice" else ""),
            f"**Starting Momentum**: {pool}" + (" (fresh pool, one per player)" if s["momentum"] is None else ""),
            f"**Inspiration**: {'refilled' if s['refill'] else 'kept where it is'}",
            f"**Cast**: {', '.join(c.sheet.roll_name for c in active) or 'nobody yet'}",
            "",
            "Joining a thread already in play? Set Momentum to the pool it has now, and keep Inspiration.",
        ]

    def _screen_start(self):
        s = self.start
        self.add_item(Button(("✓ " if s["kind"] == "canon" else "") + "Canon", lambda i: self._start_set(i, "kind", "canon"), 0,
                             style=discord.ButtonStyle.primary if s["kind"] == "canon" else discord.ButtonStyle.secondary))
        self.add_item(Button(("✓ " if s["kind"] == "practice" else "") + "Practice",
                             lambda i: self._start_set(i, "kind", "practice"), 0,
                             style=discord.ButtonStyle.primary if s["kind"] == "practice" else discord.ButtonStyle.secondary))
        self.add_item(Button(("✓ " if s["refill"] else "") + "Refill Insp.",
                             lambda i: self._start_set(i, "refill", not s["refill"]), 0))
        self.add_item(Button("Mom −", lambda i: self._start_mom(i, -1), 1))
        self.add_item(Button("Mom +", lambda i: self._start_mom(i, 1), 1))
        self.add_item(Button("Fresh Pool", lambda i: self._start_set(i, "momentum", None), 1,
                             disabled=s["momentum"] is None))
        self.add_item(Button("Start", self._start_session, 2, style=discord.ButtonStyle.success))
        self._back(2, "session")

    async def _start_set(self, interaction, key, value):
        self.start[key] = value
        await self.go(interaction, "start")

    async def _start_mom(self, interaction, delta):
        if self.start["momentum"] is None:
            active = [c for c in self.roster if c.status == "active"]
            self.start["momentum"] = len({c.owner_id for c in active if c.owner_id})
        self.start["momentum"] = max(0, min(99, self.start["momentum"] + delta))
        await self.go(interaction, "start")

    async def _start_session(self, interaction):
        ctx = await context(interaction)
        if ctx.session:
            raise UserError("This thread already has a session.")
        s = self.start
        chars = await ctx.store.characters(ctx.game.channel_id, ["active"])
        session = await ctx.store.start_session(interaction.channel.id, ctx.game.channel_id, s["kind"],
                                                [c.id for c in chars], momentum=s["momentum"], refill=s["refill"])
        names = ", ".join(c.sheet.roll_name for c in chars) or "nobody yet"
        word = "Practice session" if s["kind"] == "practice" else "Session"
        lines = [f"## 🎬 {word} started", f"• Momentum: {session.momentum}", f"• Cast: {names}",
                 "• Inspiration refilled" if s["refill"] else "• Inspiration kept where it was"]
        if s["kind"] == "practice":
            lines.append("• Inspiration, injuries, and other changes stay in this thread")
        await public(interaction, "\n".join(lines))
        await update_pin(ctx.bot, session)
        await record(ctx, ctx.game, f"{word} started with Momentum {session.momentum}. Cast: {names}.")
        await self.go(interaction, "session", f"{word} started.")

    async def _scene(self, interaction):
        async def done(inter, values):
            async def run(i):
                ctx = await context(i)
                session = running(ctx)
                gained = []
                for c in await ctx.store.cast(session):
                    res = await ctx.store.resources(c, session)
                    if res.inspiration < c.sheet.inspiration:
                        res.inspiration += 1
                        await ctx.store.save_resources(res)
                        gained.append(c.sheet.roll_name)
                title = values["title"]
                heading = f"🎞️ New scene: {title}" if title else "🎞️ New scene"
                await public(i, heading + (f". {', '.join(gained)} regain 1 Inspiration." if gained else "."))
                await record(ctx, ctx.game, heading.removeprefix("🎞️ ") + ".")
                return "New scene started."
            await self.act(run)(inter)
        await interaction.response.send_modal(TextModal("New scene", [("title", "Scene title (optional)", "", False, 80)],
                                                        done))

    def _text_cast(self):
        cast = [c.sheet.roll_name for c in self.roster if c.id in (self.ctx.session.cast_ids if self.ctx.session else [])]
        return ["Pick everyone in this session. Momentum's cap and votes follow the cast.",
                "**Cast**: " + (", ".join(cast) or "nobody")]

    def _screen_cast(self):
        options = [c for c in self.roster if c.status in ("active", "npc", "away")][:25]
        if options and self.ctx.session:
            current = set(self.ctx.session.cast_ids)
            sel = discord.ui.Select(placeholder="Cast", row=0, min_values=0, max_values=len(options), options=[
                discord.SelectOption(label=c.sheet.roll_name[:100], value=str(c.id), default=c.id in current,
                                     description=status_text(c)[:100]) for c in options])

            async def pick(interaction, sel=sel):
                async def run(i):
                    ctx = await context(i)
                    ids = [int(v) for v in sel.values]
                    session = running(ctx)
                    await ctx.store.set_cast(session.id, ids)
                    session = await ctx.store.get_session(session.id)
                    await update_pin(ctx.bot, session)
                    names = ", ".join(c.sheet.roll_name for c in await ctx.store.cast(session)) or "nobody"
                    cap = M.cap(await ctx.store.counted_players(session))
                    await public(i, f"🎭 Cast: {names}. The Momentum cap is now {cap}.")
                    await record(ctx, ctx.game, f"Cast changed to {names}.")
                    return "Cast updated."
                await guarded(interaction, self.act(run)(interaction))
            sel.callback = pick
            self.add_item(sel)
        self._back(1, "session")

    def _text_reset(self):
        return self.reset_lines

    def _screen_reset(self):
        self.add_item(Button("Confirm Reset", self._reset, 0, style=discord.ButtonStyle.danger))
        self._back(0, "session")

    async def _reset(self, interaction):
        from .ui import SnapshotUndoButton

        ctx = await context(interaction)
        store = ctx.store
        session = await store.get_session(running(ctx).id)
        snap = await store.snapshot(session)
        start = M.starting_pool(await store.counted_players(session))
        await store.set_momentum(session, start, "session reset", ctx.user.id)
        await store.refill_inspiration(session)
        await update_pin(ctx.bot, session)
        view = discord.ui.View(timeout=None)
        view.add_item(SnapshotUndoButton(snap))
        await public(interaction, "🔄 The SG reset the session: Momentum and Inspiration are back to their starting values.",
                     view=view)
        await record(ctx, ctx.game, f"{ctx.user.display_name} reset the session.\n" + "\n".join(self.reset_lines[1:]),
                     channel_id=session.thread_id)
        await self.go(interaction, "session", "Session reset. The post in the thread has an Undo button.")

    def _text_end(self):
        return self.end_lines

    def _screen_end(self):
        self.add_item(Button("End Session", self._end, 0, style=discord.ButtonStyle.danger))
        self._back(0, "session")

    async def _end(self, interaction):
        from .ui import ArchiveButton

        ctx = await context(interaction)
        session = running(ctx)
        for vote in await ctx.store.open_votes(session.id):
            await settle_vote(ctx.bot, vote.id, "passed", note="session ended, silence counts as yes")
        await ctx.store.end_session(session.id)
        await update_pin(ctx.bot, session)
        view = discord.ui.View(timeout=None)
        view.add_item(ArchiveButton(session.thread_id))
        kind = "Practice session" if session.practice else "Session"
        await public(interaction, f"🏁 {kind} ended. Rolls here no longer change Momentum or characters.", view=view)
        await record(ctx, ctx.game, f"{kind} ended.", channel_id=session.thread_id)
        await self.go(interaction, "session", f"{kind} ended.")

    # Rolls

    def _text_rolls(self):
        return ["**Request a Roll** asks players to roll, with a Difficulty you set.",
                "**SG Roll** rolls for an NPC or a one-off, with an option to keep it secret."]

    def _screen_rolls(self):
        self.add_item(Button("Request a Roll", self._request, 0, style=discord.ButtonStyle.success))
        self.add_item(Button("SG Roll", self._sg_roll, 0))
        self._back(0)

    async def _request(self, interaction):
        ctx = await context(interaction)
        await open_request_panel(interaction, ctx, host=self.host, back=self.home)

    async def _sg_roll(self, interaction):
        ctx = await context(interaction)
        await open_sg_roll_picker(interaction, ctx, host=self.host, back=self.home)

    # Momentum

    def _screen_momentum(self):
        self.add_item(Button("Add", lambda i: self._momentum_modal(i, 1), 0))
        self.add_item(Button("Remove", lambda i: self._momentum_modal(i, -1), 0))
        self.add_item(Button("Set", self._momentum_set, 0))
        self.add_item(Button("Reset", self.act(self._momentum_reset), 1))
        self.add_item(Button("Undo Last", self.act(self._momentum_undo), 1))
        self._back(1)

    async def _momentum_modal(self, interaction, sign):
        async def done(inter, values):
            amount = values["amount"]
            if not amount.isdigit() or not 0 < int(amount) <= 30:
                raise UserError("Use an amount from 1 to 30.")

            async def run(i):
                ctx = await context(i)
                new, _ = await add_momentum(ctx.bot, ctx.game, running(ctx), sign * int(amount),
                                            values["reason"] or "SG", ctx.user.id)
                return f"Momentum is now {new}."
            await self.act(run)(inter)
        await interaction.response.send_modal(TextModal("Add Momentum" if sign > 0 else "Remove Momentum", [
            ("amount", "Amount", "1", True, 2), ("reason", "Reason", "", False, 100)], done))

    async def _momentum_set(self, interaction):
        async def done(inter, values):
            value = values["value"]
            if not value.isdigit() or int(value) > 99:
                raise UserError("Use a number from 0 to 99.")

            async def run(i):
                ctx = await context(i)
                session = running(ctx)
                await ctx.store.set_momentum(session, int(value), "set by SG", ctx.user.id)
                await update_pin(ctx.bot, session)
                await record(ctx, ctx.game, f"{ctx.user.display_name} set Momentum to {value}.")
                return f"Momentum set to {value}."
            await self.act(run)(inter)
        current = str(self.ctx.session.momentum) if self.ctx.session else ""
        await interaction.response.send_modal(TextModal("Set Momentum", [("value", "Momentum", current, True, 2)], done))

    async def _momentum_reset(self, interaction) -> str:
        ctx = await context(interaction)
        session = running(ctx)
        start = M.starting_pool(await ctx.store.counted_players(session))
        await ctx.store.set_momentum(session, start, "reset by SG", ctx.user.id)
        await update_pin(ctx.bot, session)
        await record(ctx, ctx.game, f"{ctx.user.display_name} reset Momentum to {start}.")
        return f"Momentum reset to {start}."

    async def _momentum_undo(self, interaction) -> str:
        ctx = await context(interaction)
        session = running(ctx)
        row = await ctx.store.last_log(session.id)
        if row is None:
            raise UserError("Nothing to undo.")
        await ctx.store.change_momentum(session, -row["delta"], f"undo: {row['reason']}", ctx.user.id,
                                        cap_applies=False)
        await ctx.store.mark_log_undone(row["id"])
        await update_pin(ctx.bot, session)
        await record(ctx, ctx.game, f"{ctx.user.display_name} undid a Momentum change: {row['reason']} ({row['delta']:+d}).")
        return f"Undid: {row['reason']} ({row['delta']:+d})."

    # Players

    def _text_players(self):
        lines = []
        for c in self.roster:
            owner = f"<@{c.owner_id}>" if c.owner_id else "SG"
            lines.append(f"**{c.sheet.roll_name}** · {status_text(c)} · {owner}")
        return lines or ["No characters yet. Players import theirs with /character, or import one here."]

    def _screen_players(self):
        if self.roster:
            self.add_item(_select("Pick a character", [(c.sheet.roll_name, str(c.id)) for c in self.roster], None, 0,
                                  self._pick_player))
        self.add_item(Button("Import Sheet", lambda i: self.go(i, "import"), 1))
        self.add_item(Button("Get Template", self._template, 1))
        self._back(1)

    async def _template(self, interaction):
        text, file = template_message()
        await interaction.response.send_message(text, file=file, ephemeral=True)

    async def _pick_player(self, interaction, value):
        self.player = next(c for c in self.roster if c.id == int(value))
        await self.go(interaction, "player")

    def _text_player(self):
        c = self.player
        owner = f"<@{c.owner_id}>" if c.owner_id else "the SG, as an NPC"
        return [f"**{c.sheet.name}**", f"**Status**: {status_text(c)}", f"**Belongs to**: {owner}", "",
                "Open Character manages their Inspiration, injuries, rolls, and sheet."]

    def _screen_player(self):
        c = self.player
        self.add_item(_select("Status", [(s.title() if s != "npc" else "NPC", s) for s in STATUSES], c.status, 0,
                              self._set_status))
        owner = discord.ui.UserSelect(placeholder="Give to a player", row=1, min_values=1, max_values=1)

        async def pick_owner(interaction, sel=owner):
            await guarded(interaction, self.act(lambda i: self._set_owner(i, sel.values[0]))(interaction))
        owner.callback = pick_owner
        self.add_item(owner)
        self.add_item(Button("Open Character", self._open_character, 2, style=discord.ButtonStyle.success))
        self.add_item(Button("Make NPC", self.act(lambda i: self._set_owner(i, None)), 2, disabled=c.owner_id is None))
        self._back(2, "players")

    async def _set_status(self, interaction, value):
        async def run(i):
            ctx = await context(i)
            c = self.player
            if value in ("active", "away") and c.owner_id is None:
                raise UserError(f"{c.name} has no player. Give them one first.")
            await ctx.store.set_status(c.id, value)
            await public(i, f"📋 {c.name} is now {value}.")
            await record(ctx, ctx.game, f"{ctx.user.mention} set {c.name} to {value}.", character_id=c.id)
            return f"{c.name} is now {value}."
        await self.act(run)(interaction)

    async def _set_owner(self, interaction, member) -> str:
        ctx = await context(interaction)
        c = self.player
        await ctx.store.set_owner(c.id, member.id if member else None)
        if member is None:
            await ctx.store.set_status(c.id, "npc")
        elif c.status == "npc":
            await ctx.store.set_status(c.id, "active")
        who = member.mention if member else "the SG as an NPC"
        await public(interaction, f"📋 {c.name} now belongs to {who}.")
        await record(ctx, ctx.game, f"{ctx.user.mention} gave {c.name} to {who}.", character_id=c.id)
        return f"{c.name} now belongs to {who}."

    async def _open_character(self, interaction):
        ctx = await context(interaction)
        char = await ctx.store.get_character(self.player.id)
        res = await ctx.store.resources(char, ctx.session)
        panel = CharacterPanel(ctx, [char], char, res, host=self.host, back=self.back_to_player, sg_mode=True)
        await interaction.response.edit_message(content=None, embed=panel.embed(), view=panel, attachments=[])

    def _text_import(self):
        owner = f"<@{self.import_owner}>" if self.import_owner else "nobody, so it loads as an NPC"
        return [f"**Belongs to**: {owner}", "",
                "Pick a player to import a sheet for them, or leave it empty for an NPC. Then press Upload Sheet."]

    def _screen_import(self):
        owner = discord.ui.UserSelect(placeholder="Who it belongs to (empty for an NPC)", row=0, min_values=0,
                                      max_values=1)

        async def pick(interaction, sel=owner):
            self.import_owner = sel.values[0].id if sel.values else None
            await guarded(interaction, self.go(interaction, "import"))
        owner.callback = pick
        self.add_item(owner)
        self.add_item(Button("Upload Sheet", self._upload, 1, style=discord.ButtonStyle.success))
        self._back(1, "players")

    async def _upload(self, interaction):
        async def got(inter, attachment):
            sheet, text = await read_upload(attachment)
            ctx = await context(inter)
            char, replaced = await ctx.store.save_character(ctx.game.channel_id, self.import_owner, sheet, text)
            verb = "updated" if replaced else "imported"
            owner = f"<@{self.import_owner}>" if self.import_owner else "the SG, as an NPC"
            note = f"📄 {ctx.user.mention} {verb} {char.name}'s sheet. {char.name} belongs to {owner}."
            await public(inter, note)
            await record(ctx, ctx.game, note.removeprefix("📄 "), character_id=char.id)
            await self.go(inter, "players", f"{verb.title()} {char.name}.")
        await interaction.response.send_modal(UploadModal("Import a character", got))

    # Settings

    def _text_settings(self):
        g = self.ctx.game
        log = f"<#{g.sg_log_channel_id}>" if g.sg_log_channel_id else "off"
        return [f"**Vote timer**: silent players count as yes after {g.vote_hours} hours",
                f"**Dice animation**: {'on' if g.animate else 'off'}",
                f"**SG log channel**: {log}. A copy of the history goes there as it happens.",
                "", "History shows secret rolls, hidden results, and every change, privately."]

    def _screen_settings(self):
        g = self.ctx.game
        self.add_item(Button("Vote Timer", self._vote_hours, 0))
        self.add_item(Button(("✓ " if g.animate else "") + "Dice Animation", self.act(self._toggle_animation), 0))
        self.add_item(Button("History", self._history, 0))
        log = discord.ui.ChannelSelect(placeholder="SG log channel (optional)", row=1, min_values=1, max_values=1,
                                       channel_types=[discord.ChannelType.text])

        async def pick(interaction, sel=log):
            async def run(i):
                ctx = await context(i)
                channel = i.guild.get_channel(sel.values[0].id)
                try:
                    await channel.send(f"This channel gets a copy of {ctx.campaign.mention}'s history.",
                                       allowed_mentions=NO_MENTIONS)
                except (discord.HTTPException, AttributeError):
                    raise UserError("The bot can't post in that channel. Add it to the channel's permissions first.")
                await ctx.store.set_sg_log(ctx.game.channel_id, sel.values[0].id)
                return f"<#{sel.values[0].id}> now gets a copy of the history."
            await guarded(interaction, self.act(run)(interaction))
        log.callback = pick
        self.add_item(log)
        self.add_item(Button("Log Channel Off", self.act(self._log_off), 2, disabled=not g.sg_log_channel_id))
        self._back(2)

    async def _vote_hours(self, interaction):
        async def done(inter, values):
            hours = values["hours"]
            if not hours.isdigit() or not 1 <= int(hours) <= 168:
                raise UserError("Use 1 to 168 hours.")

            async def run(i):
                ctx = await context(i)
                await ctx.store.set_vote_hours(ctx.game.channel_id, int(hours))
                return f"Momentum votes now wait {hours} hours."
            await self.act(run)(inter)
        await interaction.response.send_modal(TextModal("Vote timer", [
            ("hours", "Hours before silent players count as yes", str(self.ctx.game.vote_hours), True, 3)], done))

    async def _toggle_animation(self, interaction) -> str:
        ctx = await context(interaction)
        on = not ctx.game.animate
        await ctx.store.set_animate(ctx.game.channel_id, on)
        return f"Dice animation is {'on' if on else 'off'}."

    async def _log_off(self, interaction) -> str:
        ctx = await context(interaction)
        await ctx.store.set_sg_log(ctx.game.channel_id, None)
        return "The SG log channel is off. History still has everything."

    async def _history(self, interaction):
        self.log_filter = None
        await self._load_log(interaction)

    async def _load_log(self, interaction):
        ctx = await context(interaction)
        rows = await ctx.store.events(ctx.game.channel_id, self.log_filter, 25)
        lines = []
        for r in rows:
            where = f" <#{r['channel_id']}>" if r["channel_id"] and r["channel_id"] != ctx.game.channel_id else ""
            lines.append(f"<t:{int(r['created_at'])}:R>{where} {r['text']}")
        text, kept = "", []
        for line in lines:  # newest first, as many as fit
            if len(text) + len(line) + 1 > 3600:
                break
            text += line + "\n"
            kept.append(line)
        self.log_lines = list(reversed(kept)) or ["Nothing in the history yet."]
        await self.go(interaction, "log")

    def _text_log(self):
        name = next((c.sheet.roll_name for c in self.roster if c.id == self.log_filter), None)
        return ([f"Only **{name}**", ""] if name else []) + (self.log_lines or ["Nothing in the history yet."])

    def _screen_log(self):
        if self.roster:
            options = [("Everyone", "all")] + [(c.sheet.roll_name, str(c.id)) for c in self.roster][:24]
            self.add_item(_select("Filter by character", options, str(self.log_filter) if self.log_filter else "all",
                                  0, self._filter_log))
        self._back(1, "settings")

    async def _filter_log(self, interaction, value):
        self.log_filter = None if value == "all" else int(value)
        await self._load_log(interaction)

    # Screens that need data before they show

    async def prepare(self, interaction, screen: str) -> None:
        ctx = await context(interaction)
        if screen == "reset":
            session = running(ctx)
            start = M.starting_pool(await ctx.store.counted_players(session))
            lines = ["This puts things back to the start of a session:", f"Momentum {session.momentum} → {start}"]
            for c in await ctx.store.cast(session):
                res = await ctx.store.resources(c, session)
                if res.inspiration != c.sheet.inspiration:
                    lines.append(f"{c.sheet.roll_name}'s Inspiration {res.inspiration} → {c.sheet.inspiration}")
            lines.append("Injuries stay as they are. The post gets an Undo button.")
            self.reset_lines = lines
        elif screen == "end":
            votes = await ctx.store.open_votes(running(ctx).id)
            lines = ["End this session? Rolls in this thread will no longer change Momentum or characters."]
            if votes:
                lines.append("These open votes will pass, since unanswered voters count as yes. Veto any first if you need to:")
                lines += [f"• {v.amount} Momentum for {v.reason}" for v in votes]
            self.end_lines = lines


def _bare_ctx(interaction, campaign, sg):
    """A stand-in context for a channel with no game yet, before Set Up Game."""
    return Ctx(interaction.client, interaction.client.store, None, campaign, interaction.channel, None,
               interaction.user, sg)


async def open_sg(interaction: discord.Interaction) -> None:
    campaign = campaign_channel(interaction.channel)
    if campaign is None or interaction.guild is None:
        raise UserError("Use /sg in a campaign channel or one of its threads.")
    if not is_sg(interaction.user, campaign):
        raise UserError("Only this channel's SG can use /sg. An admin makes someone SG by allowing them "
                        "Manage Threads in this channel's own permissions.")
    game = await interaction.client.store.get_game(campaign.id)
    if game is None:
        panel = SGPanel(None, campaign, True, interaction)
        await interaction.response.send_message(embed=panel.embed(), view=panel, ephemeral=True)
        return
    ctx = await context(interaction)
    panel = SGPanel(ctx, campaign, True, interaction)
    await panel.load(interaction)
    panel.rebuild()
    await interaction.response.send_message(embed=panel.embed(), view=panel, ephemeral=True)


# /roll

class CharacterPicker(Panel):
    """For a player with more than one character: pick who rolls."""

    def __init__(self, ctx: Ctx, chars: list[Character]):
        super().__init__(ctx)
        self.chars = chars[:25]
        self.rebuild()

    def embed(self) -> discord.Embed:
        return discord.Embed(title="Who's rolling?", color=discord.Color.dark_teal())

    def rebuild(self) -> None:
        self.clear_items()
        self.add_item(_select("Character", [(c.sheet.roll_name, str(c.id)) for c in self.chars], None, 0, self._pick))
        self.add_item(self.cancel_button(1))

    async def _pick(self, interaction, value):
        ctx = await context(interaction)
        char = await ctx.store.get_character(int(value))
        await open_panel(interaction, ctx, char, PanelState(char_id=char.id), host=self.host)


async def open_roll(interaction: discord.Interaction) -> None:
    ctx = await context(interaction)
    if ctx.sg:
        await open_sg_roll_picker(interaction, ctx)
        return
    mine = [c for c in await ctx.store.owned(ctx.game.channel_id, ctx.user.id) if c.status == "active"]
    if not mine:
        raise UserError("You don't have an active character in this game. Run /character to import one.")
    if len(mine) == 1:
        await open_panel(interaction, ctx, mine[0], PanelState(char_id=mine[0].id))
        return
    picker = CharacterPicker(ctx, mine)
    await interaction.response.send_message(embed=picker.embed(), view=picker, ephemeral=True)
