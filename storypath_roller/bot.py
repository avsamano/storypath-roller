from __future__ import annotations

import datetime as dt
import logging
import time

import discord
from discord import app_commands
from discord.ext import commands, tasks

from .core import UserError, record, settle_vote
from .permissions import sg_mentions
from .db import Store
from .ui import DYNAMIC_ITEMS

log = logging.getLogger(__name__)

EXTENSIONS = ["storypath_roller.commands.main"]


class RollerBot(commands.Bot):
    def __init__(self, db_path: str, dev_guild_id: int | None = None):
        intents = discord.Intents.default()  # no privileged intents needed
        super().__init__(command_prefix=commands.when_mentioned, intents=intents,
                         allowed_mentions=discord.AllowedMentions(everyone=False, roles=False, users=True))
        self.store = Store(db_path)
        self.dev_guild_id = dev_guild_id
        self.tree.on_error = self.on_app_command_error
        self._last_away_check: str | None = None
        self._last_problem: str | None = None

    async def setup_hook(self) -> None:
        await self.store.open()
        self.add_dynamic_items(*DYNAMIC_ITEMS)
        for ext in EXTENSIONS:
            await self.load_extension(ext)
        if self.dev_guild_id:
            guild = discord.Object(id=self.dev_guild_id)
            self.tree.copy_global_to(guild=guild)
            await self.tree.sync(guild=guild)
            log.info("Commands synced to test server %s", self.dev_guild_id)
        else:
            await self.tree.sync()
            log.info("Commands synced globally. New servers can take up to an hour to see them.")
        self.housekeeping.start()

    async def close(self) -> None:
        self.housekeeping.cancel()
        await self.store.close()
        await super().close()

    async def on_ready(self) -> None:
        log.info("Logged in as %s in %d servers", self.user, len(self.guilds))

    async def on_app_command_error(self, interaction: discord.Interaction, error: app_commands.AppCommandError) -> None:
        original = getattr(error, "original", error)
        if isinstance(original, UserError):
            text = str(original)
        elif isinstance(error, app_commands.CheckFailure):
            text = "You can't use that here."
        else:
            log.exception("Command failed", exc_info=original)
            text = "Something went wrong. The error is in the bot's log."
        try:
            if interaction.response.is_done():
                await interaction.followup.send(text, ephemeral=True)
            else:
                await interaction.response.send_message(text, ephemeral=True)
        except discord.HTTPException:
            pass

    @tasks.loop(minutes=5)
    async def housekeeping(self) -> None:
        """Close votes that ran out of time, send halfway reminders, and send away-date reminders."""
        try:
            now = time.time()
            for vote in await self.store.open_votes():
                if now >= vote.deadline:
                    await settle_vote(self, vote.id, "passed", note="time ran out, silence counts as yes")
                elif not vote.reminded and now >= vote.created_at + (vote.deadline - vote.created_at) / 2:
                    missing = vote.missing()
                    channel = self.get_channel(vote.channel_id) if vote.channel_id else None
                    if missing and channel:
                        hours = max(1, round((vote.deadline - now) / 3600))
                        await channel.send(
                            f"Reminder: a Momentum vote ({vote.amount} for {vote.reason}) is waiting on "
                            + " ".join(f"<@{m}>" for m in missing)
                            + f". It passes in about {hours} hours if nobody objects.",
                            reference=channel.get_partial_message(vote.message_id) if vote.message_id else None,
                            mention_author=False,
                        )
                    await self.store.mark_reminded(vote.id)
            today = dt.date.today().isoformat()
            if self._last_away_check != today:
                self._last_away_check = today
                for char in await self.store.away_due(today):
                    game = await self.store.get_game(char.game_channel_id)
                    if game:
                        await self._away_reminder(game, char)
                    await self.store.clear_away_reminder(char.id)
            self._last_problem = None
        except Exception as error:
            # This runs every five minutes, so a lasting problem is logged once, not each time.
            if repr(error) != self._last_problem:
                self._last_problem = repr(error)
                log.exception("Housekeeping failed. It won't log the same error again until something changes")

    async def _away_reminder(self, game, char) -> None:
        text = (f"{char.name} was due back today ({char.away_until}). "
                "Their player can mark them back in /character, or the SG in /sg Players.")
        await record(self, game, text, character_id=char.id)
        campaign = self.get_channel(game.channel_id)
        if campaign is None:
            return
        mentions = " ".join(sg_mentions(campaign))
        try:
            await campaign.send(f"📋 {mentions} {text}".replace("  ", " "),
                                allowed_mentions=discord.AllowedMentions(users=True, roles=True))
        except discord.HTTPException:
            log.warning("Couldn't post the away reminder in %s", game.channel_id, exc_info=True)

    @housekeeping.before_loop
    async def _wait_ready(self) -> None:
        await self.wait_until_ready()
