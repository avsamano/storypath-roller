"""Panels the SG and players fill in instead of typing: roll requests, SG rolls, initiative, and Momentum spends."""
from __future__ import annotations

import asyncio
import io
import logging
from dataclasses import dataclass, field

import discord

from . import animation, dice, momentum as M, render
from .core import Ctx, UserError, context, post_roll, record, settle_vote, update_pin, voters_for
from .db import Character
from .sheet import ATTRIBUTES, SKILLS, SheetError, display, norm, parse_pool
from .ui import HostedView, PanelHost, PanelState, RequestButton, VoteButton, guarded

PATH_TYPES = ["origin", "role", "society"]
log = logging.getLogger(__name__)


class Panel(HostedView):
    """A private panel screen that only the person who opened it can use."""

    def __init__(self, ctx: Ctx, host: PanelHost | None = None, back=None):
        super().__init__(ctx.user.id, host, back)
        self.ctx = ctx

    def embed(self) -> discord.Embed:
        raise NotImplementedError

    def rebuild(self) -> None:
        raise NotImplementedError

    async def refresh(self, interaction: discord.Interaction) -> None:
        self.rebuild()
        await interaction.response.edit_message(content=None, embed=self.embed(), view=self, attachments=[])

    async def close(self, interaction: discord.Interaction, text: str) -> None:
        """Finish: go back to the screen this came from with a note, or end the panel with text."""
        self.stop()
        if self.back is not None:
            await self.back(interaction, text)
        else:
            await interaction.response.edit_message(content=text, embed=None, view=None, attachments=[])

    def cancel_button(self, row: int) -> "Button":
        if self.back is not None:
            return Button("◂ Back", lambda i: self.close(i, None), row, style=discord.ButtonStyle.primary)
        return Button("Cancel", lambda i: self.close(i, "Cancelled."), row, style=discord.ButtonStyle.danger)


async def show(interaction: discord.Interaction, view: Panel, host: PanelHost | None) -> None:
    """Show a panel screen in a new private message, or in place of the current screen."""
    if host is not None:
        await interaction.response.edit_message(content=None, embed=view.embed(), view=view, attachments=[])
    else:
        await interaction.response.send_message(embed=view.embed(), view=view, ephemeral=True)


class Button(discord.ui.Button):
    """A panel button that runs a callback and shows UserErrors privately."""

    def __init__(self, label: str, action, row: int, style=discord.ButtonStyle.secondary, disabled: bool = False):
        super().__init__(label=label, style=style, row=row, disabled=disabled)
        self.action = action

    async def callback(self, interaction: discord.Interaction):
        await guarded(interaction, self.action(interaction))


class TextModal(discord.ui.Modal):
    """A one-off form. fields is a list of (key, label, default, required, max_length)."""

    def __init__(self, title: str, fields, on_submit):
        super().__init__(title=title)
        self.inputs = {}
        for key, label, default, required, length in fields:
            item = discord.ui.TextInput(label=label, default=default or None, required=required, max_length=length)
            self.inputs[key] = item
            self.add_item(item)
        self.done = on_submit

    async def on_submit(self, interaction: discord.Interaction):
        values = {k: str(v.value or "").strip() for k, v in self.inputs.items()}
        await guarded(interaction, self.done(interaction, values))


def _dice_number(text: str, what: str) -> int:
    if not text.isdigit() or not 0 < int(text) <= 40:
        raise UserError(f"{what} needs a number of dice from 1 to 40.")
    return int(text)


# Roll requests

def pool_text(char: Character, attribute: str, skill: str) -> str:
    """The typed pool for one character. A Path type picks that character's own Path of that type."""
    if skill.startswith("pathtype:"):
        kind = skill.split(":", 1)[1]
        path = next((p for p in char.sheet.paths if p.type == kind), None)
        if path is None:
            raise UserError(f"{char.sheet.roll_name} has no {kind.title()} Path on their sheet.")
        return f"{display(attribute)} + {path.name}"
    return f"{display(attribute)} + {display(skill)}"


async def post_request(ctx: Ctx, channel: discord.abc.Messageable, entries: list[tuple[Character, str]], *,
                       difficulty: int, complication: int, hidden: bool, note: str,
                       opposed: tuple[str, int] | None, send=None) -> None:
    """Post a roll request with a Roll button per character. entries pairs each character with their pool."""
    view = discord.ui.View(timeout=None)
    names, pools = [], []
    for char, pool in entries:
        try:
            _, count, attr, skill = parse_pool(pool, char.sheet)
        except SheetError as err:
            raise UserError(err.problems[0])
        if attr is None or skill is None:
            raise UserError("A request's pool needs an Attribute and a Skill or Path, like Presence + Persuasion.")
        req_id = await ctx.store.create_request(
            game_channel_id=ctx.game.channel_id, channel_id=channel.id, character_id=char.id,
            pool=pool, difficulty=difficulty, complication=complication, hidden=int(hidden), note=note or "",
            opposed_name=opposed[0] if opposed else None, opposed_pool=opposed[1] if opposed else None,
        )
        view.add_item(RequestButton(req_id, f"Roll for {char.sheet.roll_name}"))
        names.append(f"<@{char.owner_id}>" if char.owner_id else char.sheet.roll_name)
        pools.append(pool)
    same = len(set(pools)) == 1
    lines = [f"## 🎲 Roll {pools[0]}" if same else "## 🎲 Roll request"]
    if not same:
        lines += [f"{c.sheet.roll_name}: {p}" for (c, _), p in zip(entries, pools)]
    terms = []
    if opposed:
        terms.append(f"Opposed by {opposed[0]}")
    elif hidden:
        terms.append("Difficulty hidden")
    else:
        terms.append(f"Difficulty {difficulty}")
    if complication:
        terms.append(f"Complication +{complication}")
    lines.append(" · ".join(terms))
    if note:
        lines.append(f"*{note}*")
    lines.append(" ".join(names))
    text = "\n".join(lines)
    if send is not None:
        await send(text, view=view)
    else:
        await channel.send(text, view=view, allowed_mentions=discord.AllowedMentions(users=True))


@dataclass
class RequestState:
    char_ids: list[int] = field(default_factory=list)
    attribute: str | None = None
    skill: str | None = None
    difficulty: int = 1
    complication: int = 0
    hidden: bool = False
    note: str = ""
    opposed: tuple[str, int] | None = None
    page: str = "main"
    npc_id: int | None = None
    npc_attribute: str | None = None
    npc_skill: str | None = None


class RequestPanel(Panel):
    def __init__(self, ctx: Ctx, roster: list[Character], host: PanelHost | None = None, back=None):
        super().__init__(ctx, host, back)
        self.roster = roster[:25]
        self.npcs = [c for c in roster if c.status == "npc"][:25]
        self.state = RequestState(char_ids=[c.id for c in roster if c.status == "active"][:25])
        self.rebuild()

    def chars(self) -> list[Character]:
        by_id = {c.id: c for c in self.roster}
        return [by_id[i] for i in self.state.char_ids if i in by_id]

    def entries(self) -> list[tuple[Character, str]]:
        s = self.state
        if not s.char_ids:
            raise UserError("Pick at least one character.")
        if not s.attribute or not s.skill:
            raise UserError("Pick an Attribute and a Skill or Path.")
        return [(c, pool_text(c, s.attribute, s.skill)) for c in self.chars()]

    def npc_pool(self) -> tuple[str, int] | None:
        s = self.state
        npc = next((c for c in self.npcs if c.id == s.npc_id), None)
        if npc is None or not s.npc_attribute or not s.npc_skill:
            return None
        a, b = npc.sheet.trait_value(s.npc_attribute), npc.sheet.trait_value(s.npc_skill)
        if a is None or b is None:
            return None
        return npc.sheet.roll_name, a + b

    def embed(self) -> discord.Embed:
        s = self.state
        e = discord.Embed(title="Roll request", color=discord.Color.dark_teal())
        lines = []
        try:
            for char, pool in self.entries():
                _, count, _, _ = parse_pool(pool, char.sheet)
                lines.append(f"**{char.sheet.roll_name}**: {pool}, {count} dice")
        except UserError as err:
            lines.append(str(err))
        if s.opposed:
            lines.append(f"Opposed by **{s.opposed[0]}** with {s.opposed[1]} dice. Their successes set the Difficulty.")
        else:
            lines.append(f"Difficulty {s.difficulty}" + (", hidden from players" if s.hidden else ""))
        if s.complication:
            lines.append(f"Complication +{s.complication}")
        if s.note:
            lines.append(f"*{s.note}*")
        if s.page == "opposed":
            pool = self.npc_pool()
            lines.append("")
            lines.append("**Opposition**: pick an NPC and their pool, or add a one-off.")
            if pool:
                lines.append(f"{pool[0]} rolls {pool[1]} dice.")
        e.description = "\n".join(lines)
        return e

    def rebuild(self) -> None:
        self.clear_items()
        s = self.state
        if s.page == "opposed":
            self._opposed_page()
            return
        if s.page == "options":
            self._options_page()
            return
        options = [discord.SelectOption(label=f"{c.sheet.roll_name}"[:100], value=str(c.id),
                                        description=("NPC" if c.status == "npc" else c.status.title())[:100],
                                        default=c.id in s.char_ids)
                   for c in self.roster]
        if options:
            sel = discord.ui.Select(placeholder="Who rolls", options=options, min_values=1,
                                    max_values=len(options), row=0)

            async def pick(interaction, sel=sel):
                s.char_ids = [int(v) for v in sel.values]
                await self.refresh(interaction)
            sel.callback = pick
            self.add_item(sel)
        self.add_item(_select("Attribute", [(display(a), a) for a in ATTRIBUTES], s.attribute, 1,
                              lambda i, v: self._set(i, "attribute", v)))
        skills = [(display(k), k) for k in SKILLS] + [(f"{t.title()} Path (each their own)", f"pathtype:{t}")
                                                     for t in PATH_TYPES]
        self.add_item(_select("Skill or Path", skills, s.skill, 2, lambda i, v: self._set(i, "skill", v)))
        self.add_item(Button("Send", self._send, 3, style=discord.ButtonStyle.success))
        self.add_item(Button("Options ▸", self._to_options, 3, style=discord.ButtonStyle.primary))
        self.add_item(self.cancel_button(3))

    def _options_page(self) -> None:
        s = self.state
        locked = s.opposed is not None
        self.add_item(Button("Diff −", lambda i: self._step(i, "difficulty", -1, 0, 20), 0, disabled=locked))
        self.add_item(Button("Diff +", lambda i: self._step(i, "difficulty", 1, 0, 20), 0, disabled=locked))
        self.add_item(Button(("✓ " if s.hidden else "") + "Hidden", self._toggle_hidden, 0,
                             style=discord.ButtonStyle.primary if s.hidden else discord.ButtonStyle.secondary,
                             disabled=locked))
        self.add_item(Button("Comp −", lambda i: self._step(i, "complication", -1, 0, 10), 1))
        self.add_item(Button("Comp +", lambda i: self._step(i, "complication", 1, 0, 10), 1))
        self.add_item(Button("Note", self._note, 1))
        self.add_item(Button("Opposed ▸" if not s.opposed else "Opposition ▸", self._to_opposed, 2))
        self.add_item(Button("Send", self._send, 3, style=discord.ButtonStyle.success))
        self.add_item(Button("◂ Back", self._to_main, 3, style=discord.ButtonStyle.primary))

    def _opposed_page(self) -> None:
        s = self.state
        if self.npcs:
            self.add_item(_select("NPC from the roster", [(c.sheet.roll_name, str(c.id)) for c in self.npcs],
                                  str(s.npc_id) if s.npc_id else None, 0, self._pick_npc))
            npc = next((c for c in self.npcs if c.id == s.npc_id), None)
            sheet = npc.sheet if npc else None
            attrs = [(f"{display(a)} {sheet.attributes[a]}" if sheet else display(a), a) for a in ATTRIBUTES]
            skills = [(f"{display(k)} {sheet.skills[k]}" if sheet else display(k), k) for k in SKILLS]
            if sheet:
                skills += [(f"Path: {p.name} {p.rating}", "path:" + norm(p.name)) for p in sheet.paths][: 25 - len(skills)]
            self.add_item(_select("Their Attribute", attrs, s.npc_attribute, 1, lambda i, v: self._set(i, "npc_attribute", v)))
            self.add_item(_select("Their Skill or Path", skills, s.npc_skill, 2, lambda i, v: self._set(i, "npc_skill", v)))
        self.add_item(Button("Use this NPC", self._use_npc, 3, style=discord.ButtonStyle.primary,
                             disabled=self.npc_pool() is None))
        self.add_item(Button("One-off NPC", self._one_off, 3))
        self.add_item(Button("No opposition", self._clear_opposed, 3, disabled=s.opposed is None))
        self.add_item(Button("◂ Back", self._to_options, 4, style=discord.ButtonStyle.primary))

    async def _set(self, interaction, attr, value):
        setattr(self.state, attr, value)
        await self.refresh(interaction)

    async def _step(self, interaction, attr, delta, low, high):
        setattr(self.state, attr, max(low, min(high, getattr(self.state, attr) + delta)))
        await self.refresh(interaction)

    async def _toggle_hidden(self, interaction):
        self.state.hidden = not self.state.hidden
        await self.refresh(interaction)

    async def _to_opposed(self, interaction):
        self.state.page = "opposed"
        await self.refresh(interaction)

    async def _to_options(self, interaction):
        self.state.page = "options"
        await self.refresh(interaction)

    async def _to_main(self, interaction):
        self.state.page = "main"
        await self.refresh(interaction)

    async def _pick_npc(self, interaction, value):
        self.state.npc_id = int(value)
        await self.refresh(interaction)

    async def _use_npc(self, interaction):
        pool = self.npc_pool()
        if pool is None:
            raise UserError("Pick an NPC, an Attribute, and a Skill.")
        self.state.opposed = pool
        self.state.page = "options"
        await self.refresh(interaction)

    async def _clear_opposed(self, interaction):
        self.state.opposed = None
        await self.refresh(interaction)

    async def _one_off(self, interaction):
        async def done(inter, values):
            self.state.opposed = (values["name"] or "Opposition", _dice_number(values["pool"], "The opposition"))
            self.state.page = "options"
            await self.refresh(inter)
        default = self.state.opposed
        await interaction.response.send_modal(TextModal("One-off opposition", [
            ("name", "Name", default[0] if default else "", True, 60),
            ("pool", "Dice pool", str(default[1]) if default else "", True, 2),
        ], done))

    async def _note(self, interaction):
        async def done(inter, values):
            self.state.note = values["note"]
            await self.refresh(inter)
        await interaction.response.send_modal(TextModal("What's at stake?", [
            ("note", "Note", self.state.note, False, 200)], done))

    async def _send(self, interaction):
        s = self.state
        entries = self.entries()
        ctx = await context(interaction)
        await post_request(ctx, interaction.channel, entries, difficulty=s.difficulty, complication=s.complication,
                           hidden=s.hidden, note=s.note, opposed=s.opposed)
        await self.close(interaction, "Request sent.")


def _select(placeholder: str, options: list[tuple[str, str]], current: str | None, row: int, on_pick,
            disabled: bool = False) -> discord.ui.Select:
    sel = discord.ui.Select(
        placeholder=placeholder, row=row, disabled=disabled,
        options=[discord.SelectOption(label=label[:100], value=value, default=value == current)
                 for label, value in options[:25]])

    async def callback(interaction, sel=sel):
        await guarded(interaction, on_pick(interaction, sel.values[0]))
    sel.callback = callback
    return sel


async def open_request_panel(interaction: discord.Interaction, ctx: Ctx, host: PanelHost | None = None,
                             back=None) -> None:
    roster = await ctx.store.characters(ctx.game.channel_id, ["active", "npc"])
    if not roster:
        raise UserError("There are no characters yet. Players import theirs with /character.")
    roster.sort(key=lambda c: (c.status != "active", c.sheet.roll_name))
    await show(interaction, RequestPanel(ctx, roster, host, back), host)


# SG rolls: pick any character, or a one-off NPC

class SGRollPicker(Panel):
    def __init__(self, ctx: Ctx, roster: list[Character], host: PanelHost | None = None, back=None):
        super().__init__(ctx, host, back)
        self.roster = roster[:25]
        self.secret = False
        self.rebuild()

    def embed(self) -> discord.Embed:
        e = discord.Embed(title="SG roll", color=discord.Color.dark_teal(),
                          description="Pick a character to open their roll panel, or roll for a one-off NPC.")
        if self.secret:
            e.description += "\nOne-off NPC rolls are **secret**: only you see the result."
        return e

    def rebuild(self) -> None:
        self.clear_items()
        if self.roster:
            options = [(f"{c.sheet.roll_name} ({'NPC' if c.status == 'npc' else c.status})", str(c.id))
                       for c in self.roster]
            self.add_item(_select("Character", options, None, 0, self._pick))
        self.add_item(Button("One-off NPC", self._one_off, 1, style=discord.ButtonStyle.primary))
        self.add_item(Button(("✓ " if self.secret else "") + "Secret", self._toggle, 1,
                             style=discord.ButtonStyle.primary if self.secret else discord.ButtonStyle.secondary))
        self.add_item(self.cancel_button(1))

    async def _toggle(self, interaction):
        self.secret = not self.secret
        await self.refresh(interaction)

    async def _pick(self, interaction, value):
        from .ui import RollPanel

        ctx = await context(interaction)
        char = await ctx.store.get_character(int(value))
        res = await ctx.store.resources(char, ctx.session)
        panel = self.take_over(RollPanel(ctx, char, res, PanelState(char_id=char.id, secret=self.secret),
                                         back=self.back))
        await interaction.response.edit_message(content=None, embed=panel.embed(), view=panel)

    async def _one_off(self, interaction):
        secret = self.secret

        async def done(inter, values):
            ctx = await context(inter)
            pool = _dice_number(values["pool"], "The NPC")
            diff = values["difficulty"]
            if diff and not diff.isdigit():
                raise UserError("Difficulty needs to be a number.")
            spec = dice.RollSpec(label=f"{pool} dice", pool=pool, difficulty=int(diff) if diff else 1,
                                 note=values["note"])
            await inter.response.edit_message(content="Rolling…", embed=None, view=None)
            self.stop()
            shown = await post_roll(ctx, character=None, actor=values["name"] or "NPC", spec=spec, secret=secret)
            if shown:
                await inter.edit_original_response(content=f"🔒 {shown[0]}", embed=shown[1],
                                                   attachments=[shown[2]] if shown[2] else [])
            elif self.back is not None:
                await self.back(inter, "Rolled.")
            else:
                await inter.edit_original_response(content="Rolled. Run the command again for another.")
        await interaction.response.send_modal(TextModal("One-off NPC roll", [
            ("name", "Name", "", True, 60),
            ("pool", "Dice pool", "", True, 2),
            ("difficulty", "Difficulty (blank for 1)", "", False, 2),
            ("note", "Note", "", False, 200),
        ], done))

async def open_sg_roll_picker(interaction: discord.Interaction, ctx: Ctx, host: PanelHost | None = None,
                              back=None) -> None:
    roster = await ctx.store.characters(ctx.game.channel_id, ["npc", "active"])
    roster.sort(key=lambda c: (c.status != "npc", c.sheet.roll_name))
    await show(interaction, SGRollPicker(ctx, roster, host, back), host)


# Initiative

def initiative(sheet) -> tuple[int, int, str, list[list[int]]]:
    """The lower of Athletics + Cunning or Empathy + Dexterity (p. 101). Returns (ticks, pool, detail, chains)."""
    a = sheet.skills["athletics"] + sheet.attributes["cunning"]
    b = sheet.skills["empathy"] + sheet.attributes["dexterity"]
    pool, label = (a, "Athletics + Cunning") if a <= b else (b, "Empathy + Dexterity")
    chains = dice.roll_pool(pool)
    return dice.count_successes(chains, sheet.target), pool, f"{label} {dice.format_chains(chains)}", chains


def roll_initiative(cast, npcs, one_offs):
    """Roll for everyone. Returns the post's text, each roller's dice for the animation in rolled order, and
    small lines with each roller's dice, for a post without the animation."""
    entries, drawn = [], []
    for c in list(cast) + list(npcs):
        ticks, pool, detail, chains = initiative(c.sheet)
        entries.append((ticks, pool, c.sheet.roll_name, detail))
        drawn.append((c.sheet.roll_name, chains, c.sheet.target))
    for name, size in one_offs:
        chains = dice.roll_pool(size)
        entries.append((dice.count_successes(chains), size, name, dice.format_chains(chains)))
        drawn.append((name, chains, 8))
    entries.sort(key=lambda e: (e[0], e[1]), reverse=True)  # ties go to the bigger pool (p. 101)
    lines = ["## Initiative"] + [f"**{ticks}** · {name}" for ticks, pool, name, detail in entries]
    lines.append("-# Ties go to the bigger pool.")
    dice_lines = ["-# " + f"{name}: {detail}" for ticks, pool, name, detail in entries]
    return "\n".join(lines), drawn, dice_lines


async def initiative_file(game, drawn) -> discord.File | None:
    """The initiative animation, or None when the game has animation off or drawing fails."""
    if not game.animate or not drawn:
        return None
    try:
        data, name = await asyncio.to_thread(animation.render_initiative, drawn)
    except Exception:
        log.exception("Couldn't draw initiative")
        return None
    return discord.File(io.BytesIO(data), filename=name)


async def open_initiative_panel(interaction: discord.Interaction, ctx: Ctx, host: PanelHost | None = None,
                                back=None) -> None:
    session = ctx.session
    if session is None:
        raise UserError("Initiative needs a session in this thread.")
    cast = [c for c in await ctx.store.cast(session) if c.status in ("active", "npc")]
    npcs = [c for c in await ctx.store.characters(ctx.game.channel_id, ["npc"]) if c.id not in session.cast_ids]
    await show(interaction, InitiativePanel(ctx, cast, npcs, host, back), host)


class InitiativePanel(Panel):
    def __init__(self, ctx: Ctx, cast: list[Character], npcs: list[Character], host: PanelHost | None = None,
                 back=None):
        super().__init__(ctx, host, back)
        self.cast = cast
        self.npcs = npcs[:25]
        self.npc_ids: list[int] = []
        self.one_offs: list[tuple[str, int]] = []
        self.rebuild()

    def embed(self) -> discord.Embed:
        lines = ["**Rolling for**: " + (", ".join(c.sheet.roll_name for c in self.cast) or "nobody in the cast yet")]
        chosen = [c.sheet.roll_name for c in self.npcs if c.id in self.npc_ids]
        chosen += [f"{name} ({pool} dice)" for name, pool in self.one_offs]
        lines.append("**NPCs**: " + (", ".join(chosen) or "none"))
        return discord.Embed(title="Initiative", description="\n".join(lines), color=discord.Color.dark_teal())

    def rebuild(self) -> None:
        self.clear_items()
        if self.npcs:
            sel = discord.ui.Select(
                placeholder="NPCs from the roster", row=0, min_values=0, max_values=len(self.npcs),
                options=[discord.SelectOption(label=c.sheet.roll_name[:100], value=str(c.id), default=c.id in self.npc_ids)
                         for c in self.npcs])

            async def pick(interaction, sel=sel):
                self.npc_ids = [int(v) for v in sel.values]
                await self.refresh(interaction)
            sel.callback = pick
            self.add_item(sel)
        self.add_item(Button("Add NPC", self._add, 1))
        self.add_item(Button("Clear NPCs", self._clear, 1, disabled=not self.one_offs))
        self.add_item(Button("Roll", self._roll, 2, style=discord.ButtonStyle.success))
        self.add_item(self.cancel_button(2))

    async def _add(self, interaction):
        async def done(inter, values):
            self.one_offs.append((values["name"] or "NPC", _dice_number(values["pool"], "The NPC")))
            await self.refresh(inter)
        await interaction.response.send_modal(TextModal("One-off NPC", [
            ("name", "Name", "", True, 60), ("pool", "Initiative pool", "", True, 2)], done))

    async def _clear(self, interaction):
        self.one_offs = []
        await self.refresh(interaction)

    async def _roll(self, interaction):
        npcs = [c for c in self.npcs if c.id in self.npc_ids]
        if not self.cast and not npcs and not self.one_offs:
            raise UserError("Nobody to roll for. Add NPCs, or start a session with a cast.")
        self.ctx = await context(interaction)  # the animation may have been turned on or off
        text, drawn, dice_lines = roll_initiative(self.cast, npcs, self.one_offs)
        await interaction.response.edit_message(content="Rolling initiative…", embed=None, view=None)
        file = await initiative_file(self.ctx.game, drawn)
        extra = {"file": file} if file else {}
        if not file:
            text += "\n" + "\n".join(dice_lines)
        await interaction.channel.send(text, allowed_mentions=discord.AllowedMentions.none(), **extra)
        self.stop()
        if self.back is not None:
            await self.back(interaction, "Initiative rolled.")
        else:
            await interaction.edit_original_response(content="Initiative rolled.")


# Momentum spends

async def start_spend_vote(ctx: Ctx, amount: int, reason: str, send) -> None:
    """Take Momentum out of the pool while the table votes. send(text, view) posts the vote and returns the message."""
    session = await ctx.store.get_session(ctx.session.id)
    limit = M.max_spend(session.momentum)
    if amount > limit:
        raise UserError(f"The pool has {session.momentum}, so one spend can be at most {limit}.")
    await ctx.store.change_momentum(session, -amount, f"{reason} (pending vote)", ctx.user.id)
    voters = await voters_for(ctx.store, session, ctx.user.id)
    vote = await ctx.store.create_vote(session=session, roll_id=None, requester_id=ctx.user.id, character_id=None,
                                       amount=amount, reason=reason, voters=voters, hours=ctx.game.vote_hours)
    view = discord.ui.View(timeout=None)
    view.add_item(VoteButton(vote.id, "y"))
    view.add_item(VoteButton(vote.id, "n"))
    msg = await send(render.vote_text(vote), view)
    await ctx.store.set_vote_message(vote.id, msg.channel.id, msg.id)
    await update_pin(ctx.bot, session)
    await record(ctx, ctx.game, f"{ctx.user.display_name} asked to spend {amount} Momentum: {reason}.",
                 channel_id=session.thread_id)
    if not voters:
        await settle_vote(ctx.bot, vote.id, "passed", note="no other players to ask")


class SpendPanel(Panel):
    def __init__(self, ctx: Ctx, char: Character | None, host: PanelHost | None = None, back=None):
        super().__init__(ctx, host, back)
        self.char = char
        self.tricks = (char.sheet.skill_tricks if char else [])[:25]
        self.trick: str | None = None
        self.amount = 1
        self.reason = ""
        self.rebuild()

    def limit(self) -> int:
        return M.max_spend(self.ctx.session.momentum)

    def final_reason(self) -> str:
        if self.reason:
            return self.reason
        if self.trick and self.char:
            return f"{self.char.sheet.roll_name}'s Skill Trick {self.trick}"
        return ""

    def embed(self) -> discord.Embed:
        lines = [f"**{self.amount} Momentum**" + (f": {self.final_reason()}" if self.final_reason() else ""),
                 f"The pool has {self.ctx.session.momentum}, so one spend can be up to {self.limit()}.",
                 "Starting the vote takes the Momentum out right away. It comes back if the table rejects it."]
        if not self.final_reason():
            lines.append("Pick a Skill Trick or add a reason.")
        return discord.Embed(title="Spend Momentum", description="\n".join(lines), color=discord.Color.dark_teal())

    def rebuild(self) -> None:
        self.clear_items()
        if self.tricks:
            self.add_item(_select("Skill Trick", [(f"{t.name} ({t.cost} Momentum)", t.name) for t in self.tricks],
                                  self.trick, 0, self._pick_trick))
        self.add_item(Button("−", lambda i: self._step(i, -1), 1, disabled=self.amount <= 1))
        self.add_item(Button("+", lambda i: self._step(i, 1), 1, disabled=self.amount >= self.limit()))
        self.add_item(Button("Reason", self._reason, 1))
        self.add_item(Button("Start vote", self._start, 2, style=discord.ButtonStyle.success,
                             disabled=not self.final_reason() or self.limit() < 1))
        self.add_item(self.cancel_button(2))

    async def _pick_trick(self, interaction, value):
        self.trick = value
        trick = self.char.sheet.skill_trick(value)
        if trick:
            self.amount = max(1, min(trick.cost, self.limit()))
        await self.refresh(interaction)

    async def _step(self, interaction, delta):
        self.amount = max(1, min(self.limit(), self.amount + delta))
        await self.refresh(interaction)

    async def _reason(self, interaction):
        async def done(inter, values):
            self.reason = values["reason"]
            await self.refresh(inter)
        await interaction.response.send_modal(TextModal("What's the Momentum for?", [
            ("reason", "Reason", self.reason, False, 150)], done))

    async def _start(self, interaction):
        ctx = await context(interaction)
        if ctx.session is None:
            raise UserError("This thread's session has ended.")

        async def send(text, view):
            return await interaction.channel.send(text, view=view, allowed_mentions=discord.AllowedMentions(users=True))
        await start_spend_vote(ctx, self.amount, self.final_reason(), send)
        await self.close(interaction, "Vote started.")
