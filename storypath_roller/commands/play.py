"""/roll, /initiative, /momentum, /inspiration, /gift, /injury."""
from __future__ import annotations

import discord
from discord import app_commands
from discord.ext import commands

from .. import dice, momentum as M
from ..core import (
    UserError, add_momentum, context, injury_penalty, pick_character, post_roll, require_session, require_sg,
    record, update_pin,
)
from ..sheet import SheetError, parse_pool
from ..sheet import INJURY_PENALTY
from ..ui import PanelState, SGNoteButton, UndoLogButton, open_panel
from .common import AGAIN_CHOICES, FACET_CHOICES, LEVEL_CHOICES, character_autocomplete, gift_autocomplete, trick_autocomplete


class PlayCog(commands.Cog):
    def __init__(self, bot):
        self.bot = bot

    momentum = app_commands.Group(name="momentum", description="The group's Momentum pool", guild_only=True)
    inspiration = app_commands.Group(name="inspiration", description="Talent Inspiration", guild_only=True)
    injury = app_commands.Group(name="injury", description="Injury Conditions", guild_only=True)
    initiative = app_commands.Group(name="initiative", description="Roll initiative", guild_only=True)

    # /roll

    @app_commands.command(name="roll", description="Open the roll panel, or roll a typed pool")
    @app_commands.guild_only()
    @app_commands.describe(
        pool="Leave blank for the panel. Or type traits like Presence + Persuasion, or a number like 7",
        character="Which character, if you have more than one",
        enh="Enhancement", diff="Difficulty", comp="Complication", momentum="Momentum to spend for extra dice",
        again="10-again, 9-again, or 8-again", facet="Spend 1 Inspiration on a Facet", injured="Apply your worst injury penalty",
        note="What you're attempting", secret="SG only: only you see the result", name="SG only: roll as a one-off NPC with a number pool",
    )
    @app_commands.choices(again=AGAIN_CHOICES, facet=FACET_CHOICES)
    @app_commands.autocomplete(character=character_autocomplete)
    async def roll(
        self, interaction: discord.Interaction, pool: str | None = None, character: str | None = None,
        enh: app_commands.Range[int, -10, 20] = 0, diff: app_commands.Range[int, 0, 20] | None = None,
        comp: app_commands.Range[int, 0, 10] = 0, momentum: app_commands.Range[int, 0, 30] = 0,
        again: app_commands.Choice[int] | None = None, facet: app_commands.Choice[str] | None = None,
        injured: bool = False, note: str | None = None, secret: bool = False, name: str | None = None,
    ):
        ctx = await context(interaction)
        if (secret or name) and not ctx.sg:
            raise UserError("Only the SG can make secret rolls or roll as a one-off NPC.")
        if name:
            if not pool or not pool.strip().isdigit():
                raise UserError("A one-off NPC needs a number pool, like pool: 6.")
            spec = dice.RollSpec(label=f"{int(pool)} dice", pool=int(pool), again=again.value if again else 10,
                                 enhancement=enh, difficulty=diff if diff is not None else 1,
                                 complications=[comp] if comp else [], momentum=momentum, note=note or "")
            await interaction.response.send_message("Rolling.", ephemeral=True)
            shown = await post_roll(ctx, character=None, actor=name, spec=spec, secret=secret)
            if shown:
                await interaction.edit_original_response(content=f"🔒 {shown[0]}", embed=shown[1],
                                                         attachments=[shown[2]] if shown[2] else [])
            return

        if not pool and not character and ctx.sg:
            from ..panels import open_sg_roll_picker
            await open_sg_roll_picker(interaction, ctx)
            return
        char = await pick_character(ctx, character)
        if not pool:
            state = PanelState(char_id=char.id, enh=enh, difficulty=diff, complication=comp, note=note or "",
                               again=again.value if again else 10, facet=facet.value if facet else None,
                               injury=injured, secret=secret)
            await open_panel(interaction, ctx, char, state)
            return

        sheet = char.sheet
        try:
            label, dice_count, _, _ = parse_pool(pool, sheet)
        except SheetError as err:
            raise UserError(err.problems[0])
        complications, comp_notes = ([comp], [f"+{comp} set"]) if comp else ([], [])
        if injured:
            res = await ctx.store.resources(char, ctx.session)
            pen = injury_penalty(res)
            if pen:
                complications.append(pen[0])
                comp_notes.append(pen[1])
        spec = dice.RollSpec(
            label=label, pool=dice_count, target=sheet.target, again=again.value if again else 10,
            enhancement=enh, enhancement_notes=[f"+{enh}"] if enh else [],
            difficulty=diff if diff is not None else 1, complications=complications,
            complication_notes=comp_notes, momentum=momentum, note=note or "",
        )
        await interaction.response.send_message("Rolling.", ephemeral=True)
        try:
            shown = await post_roll(ctx, character=char, actor=sheet.roll_name, spec=spec,
                                    facet=facet.value if facet else None, secret=secret)
        except UserError as exc:
            await interaction.edit_original_response(content=str(exc))
            return
        if shown:
            await interaction.edit_original_response(content=f"🔒 {shown[0]}", embed=shown[1],
                                                     attachments=[shown[2]] if shown[2] else [])

    # /initiative

    @initiative.command(name="roll", description="Roll initiative: the lower of Athletics + Cunning or Empathy + Dexterity")
    @app_commands.autocomplete(character=character_autocomplete)
    async def initiative_roll(self, interaction: discord.Interaction, character: str | None = None):
        ctx = await context(interaction)
        char = await pick_character(ctx, character)
        line = self._initiative_line(char.sheet.roll_name, char.sheet)
        await interaction.response.send_message(line, allowed_mentions=discord.AllowedMentions.none())

    @staticmethod
    def _initiative(sheet) -> tuple[int, int, str]:
        a = sheet.skills["athletics"] + sheet.attributes["cunning"]
        b = sheet.skills["empathy"] + sheet.attributes["dexterity"]
        pool, label = (a, "Athletics + Cunning") if a <= b else (b, "Empathy + Dexterity")
        chains = dice.roll_pool(pool)
        return dice.count_successes(chains, sheet.target), pool, f"{label} {dice.format_chains(chains)}"

    def _initiative_line(self, name, sheet) -> str:
        ticks, pool, detail = self._initiative(sheet)
        return f"🎲 {name} initiative: **{ticks}** ({detail})"

    @initiative.command(name="all", description="Roll initiative for everyone in this session, plus NPCs (SG)")
    @app_commands.describe(npcs="Leave blank to pick NPCs from a panel. Or type them with pools, like Thug 5, Boss 7")
    async def initiative_all(self, interaction: discord.Interaction, npcs: str | None = None):
        ctx = await context(interaction)
        require_sg(ctx)
        session = require_session(ctx)
        cast = [c for c in await ctx.store.cast(session) if c.status in ("active", "npc")]
        if not npcs:
            from ..panels import InitiativePanel
            roster_npcs = [c for c in await ctx.store.characters(ctx.game.channel_id, ["npc"]) if c.id not in session.cast_ids]
            panel = InitiativePanel(ctx, cast, roster_npcs, self._initiative_text)
            await interaction.response.send_message(embed=panel.embed(), view=panel, ephemeral=True)
            return
        one_offs = []
        for part in npcs.split(","):
            part = part.strip()
            if not part:
                continue
            bits = part.rsplit(" ", 1)
            if len(bits) != 2 or not bits[1].isdigit():
                raise UserError(f"Write NPCs as a name then a pool, like Thug 5. {part!r} didn't work.")
            one_offs.append((bits[0], int(bits[1])))
        await interaction.response.send_message(self._initiative_text(cast, [], one_offs),
                                                allowed_mentions=discord.AllowedMentions.none())

    def _initiative_text(self, cast, npcs, one_offs) -> str:
        entries = []
        for c in list(cast) + list(npcs):
            ticks, pool, detail = self._initiative(c.sheet)
            entries.append((ticks, pool, c.sheet.roll_name, detail))
        for name, size in one_offs:
            chains = dice.roll_pool(size)
            entries.append((dice.count_successes(chains), size, name, dice.format_chains(chains)))
        entries.sort(key=lambda e: (e[0], e[1]), reverse=True)  # ties go to the bigger pool (p. 101)
        lines = [f"{i + 1}. **{name}** {ticks} ({detail})" for i, (ticks, pool, name, detail) in enumerate(entries)]
        return "**Initiative**\n" + "\n".join(lines)

    # /momentum

    @momentum.command(name="show", description="Show the session's Momentum pool")
    async def momentum_show(self, interaction: discord.Interaction):
        ctx = await context(interaction)
        session = require_session(ctx)
        players = await ctx.store.counted_players(session)
        await interaction.response.send_message(
            f"Momentum {session.momentum} of {M.cap(players)}. One spend can use up to {M.max_spend(session.momentum)}.", ephemeral=True)

    @momentum.command(name="spend", description="Spend Momentum on a Skill Trick or anything else. Starts a vote.")
    @app_commands.describe(amount="How much. Leave everything blank for the panel", reason="What it's for",
                           skill_trick="Use a Skill Trick from your sheet")
    @app_commands.autocomplete(skill_trick=trick_autocomplete)
    async def momentum_spend(self, interaction: discord.Interaction, reason: str | None = None,
                             amount: app_commands.Range[int, 1, 30] | None = None, skill_trick: str | None = None):
        ctx = await context(interaction)
        session = require_session(ctx)
        from ..panels import SpendPanel, start_spend_vote

        if not reason and not amount and not skill_trick:
            mine = [c for c in await ctx.store.owned(ctx.game.channel_id, ctx.user.id) if c.status == "active"]
            panel = SpendPanel(ctx, mine[0] if len(mine) == 1 else None)
            if panel.limit() < 1:
                raise UserError(f"The pool has {session.momentum} Momentum, which is too little to spend.")
            await interaction.response.send_message(embed=panel.embed(), view=panel, ephemeral=True)
            return
        if skill_trick:
            char = await pick_character(ctx, None)
            trick = char.sheet.skill_trick(skill_trick)
            if trick is None:
                raise UserError(f"{skill_trick} isn't one of {char.sheet.roll_name}'s Skill Tricks.")
            amount = amount or trick.cost
            reason = reason or f"{char.sheet.roll_name}'s Skill Trick {trick.name}"
        if not amount or not reason:
            raise UserError("Give an amount and a reason, or pick a Skill Trick. Or leave everything blank for the panel.")

        async def send(text, view):
            await interaction.response.send_message(text, view=view)
            return await interaction.original_response()
        await start_spend_vote(ctx, amount, reason, send)

    @momentum.command(name="add", description="Add or remove Momentum, with a reason (SG)")
    async def momentum_add(self, interaction: discord.Interaction, amount: app_commands.Range[int, -30, 30], reason: str):
        ctx = await context(interaction)
        require_sg(ctx)
        session = require_session(ctx)
        new, log_id = await add_momentum(self.bot, ctx.game, session, amount, reason, ctx.user.id)
        view = None
        if log_id:
            view = discord.ui.View(timeout=None)
            view.add_item(UndoLogButton(log_id))
        await interaction.response.send_message(f"Momentum is now {new}.", view=view or discord.utils.MISSING, ephemeral=True)

    @momentum.command(name="set", description="Set the pool to any number (SG)")
    async def momentum_set(self, interaction: discord.Interaction, value: app_commands.Range[int, 0, 99]):
        ctx = await context(interaction)
        require_sg(ctx)
        session = require_session(ctx)
        await ctx.store.set_momentum(session, value, "set by SG", ctx.user.id)
        await update_pin(self.bot, session)
        await record(ctx, ctx.game, f"{ctx.user.display_name} set Momentum to {value}.")
        await interaction.response.send_message(f"Momentum set to {value}.", ephemeral=True)

    @momentum.command(name="reset", description="Put the pool back to its starting value (SG)")
    async def momentum_reset(self, interaction: discord.Interaction):
        ctx = await context(interaction)
        require_sg(ctx)
        session = require_session(ctx)
        start = M.starting_pool(await ctx.store.counted_players(session))
        await ctx.store.set_momentum(session, start, "reset by SG", ctx.user.id)
        await update_pin(self.bot, session)
        await record(ctx, ctx.game, f"{ctx.user.display_name} reset Momentum to {start}.")
        await interaction.response.send_message(f"Momentum reset to {start}.", ephemeral=True)

    @momentum.command(name="undo", description="Undo the last Momentum change (SG)")
    async def momentum_undo(self, interaction: discord.Interaction):
        ctx = await context(interaction)
        require_sg(ctx)
        session = require_session(ctx)
        row = await ctx.store.last_log(session.id)
        if row is None:
            raise UserError("Nothing to undo.")
        await ctx.store.change_momentum(session, -row["delta"], f"undo: {row['reason']}", ctx.user.id, cap_applies=False)
        await ctx.store.mark_log_undone(row["id"])
        await update_pin(self.bot, session)
        await record(ctx, ctx.game, f"{ctx.user.display_name} undid a Momentum change: {row['reason']} ({row['delta']:+d}).")
        await interaction.response.send_message(f"Undid: {row['reason']} ({row['delta']:+d}).", ephemeral=True)

    # /inspiration and /gift

    @inspiration.command(name="show", description="Show a character's Inspiration and injuries")
    @app_commands.autocomplete(character=character_autocomplete)
    async def inspiration_show(self, interaction: discord.Interaction, character: str | None = None):
        from ..core import describe_resources

        ctx = await context(interaction)
        char = await pick_character(ctx, character, for_roll=False)
        res = await ctx.store.resources(char, ctx.session)
        await interaction.response.send_message(f"**{char.name}**\n{describe_resources(char, res)}", ephemeral=True)

    @inspiration.command(name="spend", description="Spend Inspiration on Dramatic Editing, Talented Defense, or anything else")
    @app_commands.autocomplete(character=character_autocomplete)
    async def inspiration_spend(self, interaction: discord.Interaction, amount: app_commands.Range[int, 1, 10], reason: str,
                                character: str | None = None):
        ctx = await context(interaction)
        char = await pick_character(ctx, character)
        res = await ctx.store.resources(char, ctx.session)
        if res.inspiration < amount:
            raise UserError(f"{char.sheet.roll_name} has {res.inspiration} Inspiration.")
        res.inspiration -= amount
        await ctx.store.save_resources(res)
        tag = " [practice]" if ctx.session is None or ctx.session.practice else ""
        await interaction.response.send_message(
            f"{char.sheet.roll_name} spends {amount} Inspiration: {reason}. {res.inspiration} left.{tag}")
        await record(ctx, ctx.game, f"{char.name} spent {amount} Inspiration: {reason}. {res.inspiration} left.{tag}",
                     character_id=char.id)

    @inspiration.command(name="give", description="Give Inspiration back to a character (SG)")
    @app_commands.autocomplete(character=character_autocomplete)
    async def inspiration_give(self, interaction: discord.Interaction, character: str, amount: app_commands.Range[int, 1, 10],
                               reason: str | None = None):
        ctx = await context(interaction)
        require_sg(ctx)
        char = await pick_character(ctx, character, for_roll=False)
        res = await ctx.store.resources(char, ctx.session)
        res.inspiration = min(res.inspiration + amount, char.sheet.inspiration)
        await ctx.store.save_resources(res)
        await interaction.response.send_message(
            f"{char.sheet.roll_name} regains Inspiration{f' ({reason})' if reason else ''}. Now {res.inspiration}.")
        await record(ctx, ctx.game, f"{ctx.user.display_name} gave {char.name} Inspiration{f' ({reason})' if reason else ''}. "
                                    f"Now {res.inspiration}.", character_id=char.id)

    @inspiration.command(name="set", description="Set a character's current Inspiration (SG)")
    @app_commands.autocomplete(character=character_autocomplete)
    async def inspiration_set(self, interaction: discord.Interaction, character: str, value: app_commands.Range[int, 0, 10]):
        ctx = await context(interaction)
        require_sg(ctx)
        char = await pick_character(ctx, character, for_roll=False)
        res = await ctx.store.resources(char, ctx.session)
        old = res.inspiration
        res.inspiration = min(value, char.sheet.inspiration)
        await ctx.store.save_resources(res)
        await interaction.response.send_message(
            f"{char.sheet.roll_name}'s Inspiration is now {res.inspiration} (was {old}).", ephemeral=True)
        await record(ctx, ctx.game, f"{ctx.user.display_name} set {char.name}'s Inspiration to {res.inspiration} (was {old}).",
                     character_id=char.id)

    @app_commands.command(name="gift", description="Use a Gift and spend its Inspiration")
    @app_commands.guild_only()
    @app_commands.autocomplete(gift=gift_autocomplete, character=character_autocomplete)
    async def gift(self, interaction: discord.Interaction, gift: str, character: str | None = None, note: str | None = None):
        ctx = await context(interaction)
        char = await pick_character(ctx, character)
        g = char.sheet.gift(gift)
        if g is None:
            raise UserError(f"{gift} isn't one of {char.sheet.roll_name}'s Gifts.")
        res = await ctx.store.resources(char, ctx.session)
        if res.inspiration < g.cost:
            raise UserError(f"{g.name} costs {g.cost} Inspiration, and {char.sheet.roll_name} has {res.inspiration}.")
        res.inspiration -= g.cost
        await ctx.store.save_resources(res)
        public_name = "a secret Gift" if g.secret else g.name
        cost_note = f" ({g.cost} Inspiration, {res.inspiration} left)" if g.cost else ""
        text = f"✨ {char.sheet.roll_name} uses {public_name}{cost_note}."
        if note:
            text += f" {note}"
        if not g.secret and g.effect:
            text += f"\n> {g.effect}"
        event = await record(ctx, ctx.game, f"{char.name} used {g.name}{' (secret)' if g.secret else ''}{cost_note}."
                                            + (f" {note}" if note else ""), character_id=char.id)
        view = discord.utils.MISSING
        if g.secret:
            view = discord.ui.View(timeout=None)
            view.add_item(SGNoteButton(event))
        await interaction.response.send_message(text, view=view, allowed_mentions=discord.AllowedMentions.none())

    # /injury

    @injury.command(name="take", description="Fill an Injury Condition box")
    @app_commands.choices(level=LEVEL_CHOICES)
    @app_commands.autocomplete(character=character_autocomplete)
    async def injury_take(self, interaction: discord.Interaction, level: app_commands.Choice[str], character: str | None = None):
        ctx = await context(interaction)
        char = await pick_character(ctx, character, for_roll=False)
        res = await ctx.store.resources(char, ctx.session)
        track = char.sheet.injury_track()
        open_boxes = list(track)
        for filled in res.injuries:
            if filled in open_boxes:
                open_boxes.remove(filled)
        name = char.sheet.roll_name
        if not open_boxes:
            if res.taken_out:
                raise UserError(f"{name} is already Taken Out.")
            res.taken_out = True
            await ctx.store.save_resources(res)
            text = f"💥 {name} has no boxes left and is **Taken Out**."
            view = discord.utils.MISSING
            if ctx.session:
                new, log_id = await add_momentum(self.bot, ctx.game, ctx.session, M.TAKEN_OUT_MOMENTUM, f"{name} Taken Out", None)
                text += f" The group gains {M.TAKEN_OUT_MOMENTUM} Momentum (now {new})."
                if log_id:
                    view = discord.ui.View(timeout=None)
                    view.add_item(UndoLogButton(log_id))
            await interaction.response.send_message(text, view=view)
            await record(ctx, ctx.game, f"{char.name} was Taken Out.", character_id=char.id)
            return
        if level.value not in open_boxes:
            left = ", ".join(sorted(set(b.title() for b in open_boxes)))
            raise UserError(f"{name} has no open {level.name} box. Open boxes: {left}.")
        res.injuries.append(level.value)
        await ctx.store.save_resources(res)
        pen = INJURY_PENALTY[level.value]
        await interaction.response.send_message(
            f"🩸 {name} takes an {level.value.title()} Condition (+{pen} Complication on related actions).")
        await record(ctx, ctx.game, f"{char.name} took an {level.value.title()} Condition.", character_id=char.id)

    @injury.command(name="heal", description="Clear an Injury Condition box")
    @app_commands.choices(level=LEVEL_CHOICES)
    @app_commands.autocomplete(character=character_autocomplete)
    async def injury_heal(self, interaction: discord.Interaction, level: app_commands.Choice[str], character: str | None = None):
        ctx = await context(interaction)
        char = await pick_character(ctx, character, for_roll=False)
        res = await ctx.store.resources(char, ctx.session)
        if level.value not in res.injuries:
            raise UserError(f"{char.sheet.roll_name} has no {level.value.title()} Condition.")
        res.injuries.remove(level.value)
        res.taken_out = False
        await ctx.store.save_resources(res)
        await interaction.response.send_message(f"{char.sheet.roll_name} heals an {level.value.title()} Condition.")
        await record(ctx, ctx.game, f"{char.name} healed an {level.value.title()} Condition.", character_id=char.id)


async def setup(bot):
    await bot.add_cog(PlayCog(bot))
