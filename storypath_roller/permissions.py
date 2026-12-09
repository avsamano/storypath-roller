"""Who counts as a Storyguide.

A person is a campaign channel's SG when the channel's own permission overwrites allow them
Manage Threads, directly or through one of their roles. Server-wide permissions, including
Administrator, don't count, so admins aren't SGs in every game.
"""
from __future__ import annotations

from dataclasses import dataclass

import discord


@dataclass
class Grant:
    target_id: int
    is_role: bool
    allow: bool | None  # True allowed, False denied, None not set


def decide(grants: list[Grant], user_id: int, role_ids: set[int]) -> bool:
    """A member-specific overwrite wins over role overwrites, as in Discord's own rules."""
    member = [g for g in grants if not g.is_role and g.target_id == user_id and g.allow is not None]
    if member:
        return bool(member[-1].allow)
    roles = [g for g in grants if g.is_role and g.target_id in role_ids and g.allow is not None]
    if any(g.allow for g in roles):
        return True
    return False


def channel_grants(channel: discord.abc.GuildChannel) -> list[Grant]:
    grants = []
    for target, overwrite in channel.overwrites.items():
        allow = overwrite.manage_threads
        if isinstance(target, discord.Role):
            is_role = True
        elif isinstance(target, (discord.Member, discord.User)):
            is_role = False
        else:  # discord.Object for members the bot hasn't cached
            is_role = getattr(target, "type", None) is discord.Role
        if not is_role and target.id == channel.guild.id:
            is_role = True  # @everyone
        grants.append(Grant(target.id, is_role, allow))
    return grants


def campaign_channel(channel: discord.abc.Messageable | None) -> discord.abc.GuildChannel | None:
    """The campaign channel for a channel or a thread inside it."""
    if isinstance(channel, discord.Thread):
        return channel.parent
    return channel if isinstance(channel, discord.abc.GuildChannel) else None


def is_sg(member: discord.abc.User, channel: discord.abc.GuildChannel | None) -> bool:
    if channel is None or not isinstance(member, discord.Member):
        return False
    role_ids = {r.id for r in member.roles}
    return decide(channel_grants(channel), member.id, role_ids)


def sg_mentions(channel: discord.abc.GuildChannel) -> list[str]:
    """Mentions for everyone the channel names as SG, for reminders."""
    out = []
    for g in channel_grants(channel):
        if g.allow and g.target_id != channel.guild.id:
            out.append(f"<@&{g.target_id}>" if g.is_role else f"<@{g.target_id}>")
    return out
