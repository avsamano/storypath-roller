"""The bot's four commands. Everything else lives in the panels they open."""
from __future__ import annotations

import discord
from discord import app_commands
from discord.ext import commands

from ..home import open_character, open_roll, open_sg

HELP = (
    "**Storypath Roller** has four commands. Each opens a private panel only you can see. Results post for everyone.\n\n"
    "**/roll** opens your roll panel: pick an Attribute and a Skill, add bonuses or Momentum, and roll.\n"
    "**/character** shows your character at a glance, with buttons for Inspiration, Gifts, injuries, Momentum, "
    "your sheet, initiative, roll history, and going away. With no character yet, it walks you through importing one.\n"
    "**/sg** is the Storyguide's panel: sessions, roll requests, NPC and secret rolls, initiative, Momentum, "
    "players, and settings.\n"
    "**/help** shows this.\n\n"
    "Buttons on posts work for whoever they're meant for: Roll on a request, Approve or Reject on a Momentum vote, "
    "and 🔒 SG for the Storyguide.\n"
    "The SG of a campaign channel is whoever has Manage Threads in that channel's own permissions.\n"
    "Full guide: <https://github.com/avsamano/storypath-roller/wiki>"
)


class MainCog(commands.Cog):
    def __init__(self, bot):
        self.bot = bot

    @app_commands.command(name="roll", description="Open your roll panel")
    @app_commands.guild_only()
    async def roll(self, interaction: discord.Interaction):
        await open_roll(interaction)

    @app_commands.command(name="character", description="Your character: Inspiration, injuries, Momentum, sheet, and more")
    @app_commands.guild_only()
    async def character(self, interaction: discord.Interaction):
        await open_character(interaction)

    @app_commands.command(name="sg", description="The Storyguide's panel: sessions, requests, Momentum, players, settings")
    @app_commands.guild_only()
    async def sg(self, interaction: discord.Interaction):
        await open_sg(interaction)

    @app_commands.command(name="help", description="How to use Storypath Roller")
    async def help(self, interaction: discord.Interaction):
        await interaction.response.send_message(HELP, ephemeral=True)


async def setup(bot):
    await bot.add_cog(MainCog(bot))
