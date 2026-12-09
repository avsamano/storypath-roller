from __future__ import annotations

import discord
from discord import app_commands

from ..permissions import campaign_channel, is_sg


async def character_autocomplete(interaction: discord.Interaction, current: str) -> list[app_commands.Choice[str]]:
    campaign = campaign_channel(interaction.channel)
    if campaign is None:
        return []
    store = interaction.client.store
    chars = await store.characters(campaign.id)
    sg = is_sg(interaction.user, campaign)
    current = current.lower()
    out = []
    for c in chars:
        if not sg and c.owner_id != interaction.user.id:
            continue
        try:
            label = c.sheet.roll_name
        except Exception:
            label = c.name
        if current and current not in c.name.lower() and current not in label.lower():
            continue
        tag = "" if c.status == "active" else f" ({c.status})"
        out.append(app_commands.Choice(name=f"{c.name}{tag}"[:100], value=str(c.id)))
    return out[:25]


async def gift_autocomplete(interaction: discord.Interaction, current: str) -> list[app_commands.Choice[str]]:
    campaign = campaign_channel(interaction.channel)
    if campaign is None:
        return []
    store = interaction.client.store
    char_value = getattr(interaction.namespace, "character", None)
    chars = []
    if char_value:
        c = await store.find_character(campaign.id, str(char_value))
        if c:
            chars = [c]
    else:
        chars = [c for c in await store.owned(campaign.id, interaction.user.id) if c.status == "active"]
    out = []
    for c in chars:
        for g in c.sheet.gifts:
            if current.lower() in g.name.lower():
                cost = f" ({g.cost} Inspiration)" if g.cost else " (free)"
                out.append(app_commands.Choice(name=f"{g.name}{cost}"[:100], value=g.name))
    return out[:25]


async def trick_autocomplete(interaction: discord.Interaction, current: str) -> list[app_commands.Choice[str]]:
    campaign = campaign_channel(interaction.channel)
    if campaign is None:
        return []
    store = interaction.client.store
    chars = [c for c in await store.owned(campaign.id, interaction.user.id) if c.status == "active"]
    out = []
    for c in chars:
        for t in c.sheet.skill_tricks:
            if current.lower() in t.name.lower():
                out.append(app_commands.Choice(name=f"{t.name} ({t.cost} Momentum)"[:100], value=t.name))
    return out[:25]


FACET_CHOICES = [
    app_commands.Choice(name="Destructive", value="destructive"),
    app_commands.Choice(name="Intuitive", value="intuitive"),
    app_commands.Choice(name="Reflective", value="reflective"),
]
AGAIN_CHOICES = [
    app_commands.Choice(name="10-again (normal)", value=10),
    app_commands.Choice(name="9-again", value=9),
    app_commands.Choice(name="8-again", value=8),
]
LEVEL_CHOICES = [
    app_commands.Choice(name="Bruised (+1)", value="bruised"),
    app_commands.Choice(name="Injured (+2)", value="injured"),
    app_commands.Choice(name="Maimed (+4)", value="maimed"),
]
STATUS_CHOICES = [app_commands.Choice(name=s.title(), value=s) for s in ["active", "away", "retired", "npc", "dead"]]
