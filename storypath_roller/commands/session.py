"""/session, /scene, /request."""
from __future__ import annotations

import discord
from discord import app_commands
from discord.ext import commands

from .. import momentum as M
from ..core import UserError, context, pick_character, record, require_session, require_sg, settle_vote, update_pin
from ..sheet import SheetError, parse_pool
from ..ui import ArchiveButton, RequestButton, SnapshotUndoButton
from .common import character_autocomplete


class ResetConfirm(discord.ui.View):
    def __init__(self, cog, ctx, preview: str):
        super().__init__(timeout=300)
        self.cog, self.ctx, self.preview = cog, ctx, preview

    async def interaction_check(self, interaction: discord.Interaction) -> bool:
        return interaction.user.id == self.ctx.user.id

    @discord.ui.button(label="Confirm reset", style=discord.ButtonStyle.danger)
    async def confirm(self, interaction: discord.Interaction, button):
        ctx = self.ctx
        store = ctx.store
        session = await store.get_session(ctx.session.id)
        snap = await store.snapshot(session)
        start = M.starting_pool(await store.counted_players(session))
        await store.set_momentum(session, start, "session reset", ctx.user.id)
        await store.refill_inspiration(session)
        self.stop()
        await interaction.response.edit_message(content="Session reset.", view=None)
        await update_pin(self.cog.bot, session)
        view = discord.ui.View(timeout=None)
        view.add_item(SnapshotUndoButton(snap))
        await ctx.channel.send("🔄 The SG reset the session: Momentum and Inspiration are back to their starting values.",
                               view=view)
        await record(ctx, ctx.game, f"{ctx.user.display_name} reset the session.\n{self.preview}", channel_id=session.thread_id)

    @discord.ui.button(label="Cancel", style=discord.ButtonStyle.secondary)
    async def cancel(self, interaction: discord.Interaction, button):
        self.stop()
        await interaction.response.edit_message(content="Reset cancelled.", view=None)


class EndConfirm(discord.ui.View):
    def __init__(self, cog, ctx):
        super().__init__(timeout=300)
        self.cog, self.ctx = cog, ctx

    async def interaction_check(self, interaction: discord.Interaction) -> bool:
        return interaction.user.id == self.ctx.user.id

    @discord.ui.button(label="End session", style=discord.ButtonStyle.danger)
    async def confirm(self, interaction: discord.Interaction, button):
        ctx = self.ctx
        store = ctx.store
        session = ctx.session
        for vote in await store.open_votes(session.id):
            await settle_vote(self.cog.bot, vote.id, "passed", note="session ended, silence counts as yes")
        await store.end_session(session.id)
        self.stop()
        await interaction.response.edit_message(content="Session ended.", view=None)
        await update_pin(self.cog.bot, session)
        view = discord.ui.View(timeout=None)
        view.add_item(ArchiveButton(session.thread_id))
        kind = "Practice session" if session.practice else "Session"
        await ctx.channel.send(f"🏁 {kind} ended. Rolls here no longer change Momentum or characters.", view=view)
        await record(ctx, ctx.game, f"{kind} ended.", channel_id=session.thread_id)

    @discord.ui.button(label="Cancel", style=discord.ButtonStyle.secondary)
    async def cancel(self, interaction: discord.Interaction, button):
        self.stop()
        await interaction.response.edit_message(content="Still going.", view=None)


class SessionCog(commands.Cog):
    def __init__(self, bot):
        self.bot = bot

    session = app_commands.Group(name="session", description="Session threads (SG)", guild_only=True)
    scene = app_commands.Group(name="scene", description="Scenes (SG)", guild_only=True)

    async def _start(self, interaction: discord.Interaction, kind: str, momentum: int | None, refill: bool):
        ctx = await context(interaction)
        require_sg(ctx)
        if not isinstance(interaction.channel, discord.Thread):
            raise UserError("Start sessions inside a thread of the campaign channel.")
        if ctx.session:
            raise UserError("This thread already has a session. End it first with /session end.")
        chars = await ctx.store.characters(ctx.game.channel_id, ["active"])
        session = await ctx.store.start_session(interaction.channel.id, ctx.game.channel_id, kind,
                                                [c.id for c in chars], momentum=momentum, refill=refill)
        names = ", ".join(c.sheet.roll_name for c in chars) or "nobody yet"
        word = "Practice session" if kind == "practice" else "Session"
        parts = [f"🎬 {word} started. Momentum {session.momentum}. Cast: {names}."]
        parts.append("Inspiration refilled." if refill else "Inspiration kept where it was.")
        if kind == "practice":
            parts.append("Inspiration, injuries, and other changes stay in this thread.")
        await interaction.response.send_message(" ".join(parts))
        await update_pin(self.bot, session)
        await record(ctx, ctx.game, f"{word} started with Momentum {session.momentum}. Cast: {names}.")

    START_HELP = {
        "momentum": "Leave blank for a fresh pool. When joining a thread already in play, set the pool it has now.",
        "refill_inspiration": "Refill everyone's Inspiration. Turn off when joining a thread already in play.",
    }

    @session.command(name="start", description="Start a canon session in this thread")
    @app_commands.describe(**START_HELP)
    async def start(self, interaction: discord.Interaction, momentum: app_commands.Range[int, 0, 99] | None = None,
                    refill_inspiration: bool = True):
        await self._start(interaction, "canon", momentum, refill_inspiration)

    @session.command(name="practice", description="Start a practice session. Changes to characters stay in this thread.")
    @app_commands.describe(**START_HELP)
    async def practice(self, interaction: discord.Interaction, momentum: app_commands.Range[int, 0, 99] | None = None,
                       refill_inspiration: bool = True):
        await self._start(interaction, "practice", momentum, refill_inspiration)

    @session.command(name="cast", description="Add or remove a character from this session")
    @app_commands.choices(action=[app_commands.Choice(name="Add", value="add"), app_commands.Choice(name="Remove", value="remove")])
    @app_commands.autocomplete(character=character_autocomplete)
    async def cast(self, interaction: discord.Interaction, action: app_commands.Choice[str], character: str):
        ctx = await context(interaction)
        require_sg(ctx)
        session = require_session(ctx)
        char = await pick_character(ctx, character, for_roll=False)
        ids = list(session.cast_ids)
        if action.value == "add":
            if char.id in ids:
                raise UserError(f"{char.name} is already in this session.")
            ids.append(char.id)
        else:
            if char.id not in ids:
                raise UserError(f"{char.name} isn't in this session.")
            ids.remove(char.id)
        await ctx.store.set_cast(session.id, ids)
        await update_pin(self.bot, session)
        players = await ctx.store.counted_players(await ctx.store.get_session(session.id))
        verb = "joins" if action.value == "add" else "leaves"
        await interaction.response.send_message(f"{char.sheet.roll_name} {verb} the session. The Momentum cap is now {M.cap(players)}.")

    @session.command(name="reset", description="Redo a new session's resets without leaving this thread")
    async def reset(self, interaction: discord.Interaction):
        ctx = await context(interaction)
        require_sg(ctx)
        session = require_session(ctx)
        store = ctx.store
        start = M.starting_pool(await store.counted_players(session))
        lines = [f"Momentum {session.momentum} → {start}"]
        for c in await store.cast(session):
            res = await store.resources(c, session)
            if res.inspiration != c.sheet.inspiration:
                lines.append(f"{c.sheet.roll_name}'s Inspiration {res.inspiration} → {c.sheet.inspiration}")
        preview = "\n".join(lines) + "\nInjuries stay as they are."
        await interaction.response.send_message(f"This will change:\n{preview}", view=ResetConfirm(self, ctx, preview), ephemeral=True)

    @session.command(name="end", description="End the session in this thread")
    async def end(self, interaction: discord.Interaction):
        ctx = await context(interaction)
        require_sg(ctx)
        require_session(ctx)
        votes = await ctx.store.open_votes(ctx.session.id)
        text = "End this session?"
        if votes:
            listing = "\n".join(f"• {v.amount} Momentum for {v.reason}" for v in votes)
            text += f"\nThese open votes will pass, since unanswered voters count as yes. Veto any first if you need to:\n{listing}"
        await interaction.response.send_message(text, view=EndConfirm(self, ctx), ephemeral=True)

    @scene.command(name="new", description="Start a new scene. Each character in the session regains 1 Inspiration.")
    async def scene_new(self, interaction: discord.Interaction, title: str | None = None):
        ctx = await context(interaction)
        require_sg(ctx)
        session = require_session(ctx)
        gained = []
        for c in await ctx.store.cast(session):
            res = await ctx.store.resources(c, session)
            if res.inspiration < c.sheet.inspiration:
                res.inspiration += 1
                await ctx.store.save_resources(res)
                gained.append(c.sheet.roll_name)
        heading = f"🎞️ New scene: {title}" if title else "🎞️ New scene"
        text = heading + (f". {', '.join(gained)} regain 1 Inspiration." if gained else ".")
        await interaction.response.send_message(text)

    @app_commands.command(name="request", description="Ask characters to roll, with Difficulty set by you (SG)")
    @app_commands.guild_only()
    @app_commands.describe(
        character="Who rolls", pool="Traits, like Presence + Persuasion", difficulty="Difficulty",
        complication="Complication", hidden="Keep the Difficulty secret. The roll gets an SG button that shows you the full result.",
        note="What's at stake", character2="Another character", character3="Another character",
        opposed_by="Name of an NPC rolling against them", opposed_pool="That NPC's dice pool",
    )
    @app_commands.autocomplete(character=character_autocomplete, character2=character_autocomplete, character3=character_autocomplete)
    async def request(self, interaction: discord.Interaction, character: str, pool: str,
                      difficulty: app_commands.Range[int, 0, 20] = 1, complication: app_commands.Range[int, 0, 10] = 0,
                      hidden: bool = False, note: str | None = None, character2: str | None = None,
                      character3: str | None = None, opposed_by: str | None = None,
                      opposed_pool: app_commands.Range[int, 1, 30] | None = None):
        ctx = await context(interaction)
        require_sg(ctx)
        if bool(opposed_by) != bool(opposed_pool):
            raise UserError("An opposed roll needs both a name and a pool for the opposition.")
        view = discord.ui.View(timeout=None)
        names = []
        for name in (character, character2, character3):
            if not name:
                continue
            char = await pick_character(ctx, name, for_roll=False)
            try:
                _, _, attr, skill = parse_pool(pool, char.sheet)
            except SheetError as err:
                raise UserError(err.problems[0])
            if attr is None or skill is None:
                raise UserError("A request's pool needs an Attribute and a Skill or Path, like Presence + Persuasion.")
            req_id = await ctx.store.create_request(
                game_channel_id=ctx.game.channel_id, channel_id=interaction.channel.id, character_id=char.id,
                pool=pool, difficulty=difficulty, complication=complication, hidden=int(hidden), note=note or "",
                opposed_name=opposed_by, opposed_pool=opposed_pool,
            )
            view.add_item(RequestButton(req_id, f"Roll for {char.sheet.roll_name}"))
            names.append(f"<@{char.owner_id}>" if char.owner_id else char.sheet.roll_name)
        parts = [f"🎲 Roll request: **{pool}**"]
        if opposed_by:
            parts.append(f"opposed by {opposed_by}")
        elif not hidden:
            parts.append(f"Difficulty {difficulty}")
        if complication:
            parts.append(f"Complication +{complication}")
        text = ", ".join(parts) + "."
        if note:
            text += f"\n*{note}*"
        text += "\n" + " ".join(names)
        await interaction.response.send_message(text, view=view)


async def setup(bot):
    await bot.add_cog(SessionCog(bot))
