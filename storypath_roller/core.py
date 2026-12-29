"""Shared game actions used by commands and buttons."""
from __future__ import annotations

import asyncio
import logging
from dataclasses import dataclass
from typing import TYPE_CHECKING

import discord

from . import animation, dice, momentum as M, render
from .db import Character, Game, Resources, Session, Store
from .permissions import campaign_channel, is_sg
from .sheet import INJURY_PENALTY, display

if TYPE_CHECKING:
    from .bot import RollerBot

log = logging.getLogger(__name__)


class UserError(Exception):
    """Something the person can fix. The message is shown to them privately."""


@dataclass
class Ctx:
    bot: "RollerBot"
    store: Store
    game: Game
    campaign: discord.abc.GuildChannel
    channel: discord.abc.Messageable
    session: Session | None
    user: discord.Member
    sg: bool


async def context(interaction: discord.Interaction) -> Ctx:
    bot = interaction.client
    campaign = campaign_channel(interaction.channel)
    if campaign is None or interaction.guild is None:
        raise UserError("Use this in a campaign channel or one of its threads.")
    game = await bot.store.get_game(campaign.id)
    if game is None:
        raise UserError("This channel has no game yet. Its SG can set one up with /sg.")
    session = None
    if isinstance(interaction.channel, discord.Thread):
        session = await bot.store.active_session(interaction.channel.id)
    return Ctx(bot, bot.store, game, campaign, interaction.channel, session, interaction.user,
               is_sg(interaction.user, campaign))


async def record(ctx_or_bot, game: Game, text: str, *, channel_id: int | None = None,
                 character_id: int | None = None, embed: discord.Embed | None = None) -> int:
    """Save an event for the history in /sg Settings, and copy it to the SG log channel if the game has one. Returns the event's id."""
    bot = ctx_or_bot.bot if isinstance(ctx_or_bot, Ctx) else ctx_or_bot
    if channel_id is None and isinstance(ctx_or_bot, Ctx):
        channel_id = ctx_or_bot.channel.id
    event_id = await bot.store.add_event(game.channel_id, text, channel_id, character_id)
    if not game.sg_log_channel_id:
        return event_id
    channel = bot.get_channel(game.sg_log_channel_id)
    if channel is None:
        try:
            channel = await bot.fetch_channel(game.sg_log_channel_id)
        except discord.HTTPException:
            log.warning("SG log channel %s is missing", game.sg_log_channel_id)
            return event_id
    content = f"<#{channel_id}> {text}" if channel_id and channel_id != game.channel_id else text
    try:
        await channel.send(content, embed=embed, allowed_mentions=discord.AllowedMentions.none())
    except discord.HTTPException:
        log.warning("Couldn't post to SG log %s", game.sg_log_channel_id, exc_info=True)
    return event_id


def sg_view_needed(payload: dict) -> bool:
    """Whether a roll message needs its SG button: hidden results, or Consolation the SG may undo."""
    spec = payload.get("result", {}).get("spec", {})
    return bool(spec.get("difficulty_hidden") or payload.get("opposed")
                or (payload.get("consolation") and not payload.get("consolation_undone")))


async def roll_file(game: Game, payload: dict, animate: str = "all") -> discord.File | None:
    """The dice animation for a roll, or None when the game has it turned off or drawing fails."""
    if not game.animate:
        return None
    result = dice.RollResult.from_dict(payload["result"])
    try:
        data, name = await asyncio.to_thread(
            animation.render, result.base, result.momentum_dice, target=result.spec.target,
            momentum_state=payload.get("momentum_status"), animate=animate)
    except Exception:
        log.exception("Couldn't draw the dice")
        return None
    import io

    return discord.File(io.BytesIO(data), filename=name)


async def momentum_status(store: Store, session: Session | None) -> str | None:
    if session is None:
        return None
    session = await store.get_session(session.id)
    players = await store.counted_players(session)
    return render.momentum_text(session.momentum, M.cap(players))


async def update_pin(bot: "RollerBot", session: Session) -> None:
    """Keep the pinned Momentum tracker in the session thread current."""
    store = bot.store
    session = await store.get_session(session.id)
    thread = bot.get_channel(session.thread_id)
    if thread is None:
        return
    players = await store.counted_players(session)
    cast = ", ".join(c.sheet.roll_name for c in await store.cast(session)) or "nobody yet"
    kind = "Practice session" if session.practice else "Session"
    text = (f"**{kind} tracker**\nMomentum: **{session.momentum}** of {M.cap(players)} "
            f"(started at {session.start_momentum}, spend up to {M.max_spend(session.momentum)} at once)\nCast: {cast}")
    if not session.active:
        text += "\nThis session has ended."
    try:
        if session.pin_message_id:
            msg = thread.get_partial_message(session.pin_message_id)
            await msg.edit(content=text)
            return
    except discord.HTTPException:
        pass
    try:
        msg = await thread.send(text, allowed_mentions=discord.AllowedMentions.none())
        await store.set_pin(session.id, msg.id)
        try:
            await msg.pin()
        except discord.HTTPException:
            log.info("Couldn't pin the tracker in %s. The bot needs Pin Messages.", thread.id)
    except discord.HTTPException:
        log.warning("Couldn't post the tracker in %s", thread.id, exc_info=True)


async def add_momentum(bot: "RollerBot", game: Game, session: Session, delta: int, reason: str, user_id: int | None
                       ) -> tuple[int, int | None]:
    """Change the pool and update the tracker. Returns the new pool and the change's log id, for Undo buttons."""
    new, changed = await bot.store.change_momentum(session, delta, reason, user_id)
    log_id = None
    if changed:
        log_id = await bot.store.last_log_id(session.id)
        await update_pin(bot, session)
        sign = "+" if changed > 0 else ""
        await record(bot, game, f"Momentum {sign}{changed} ({reason}). Pool is now {new}.", channel_id=session.thread_id)
    return new, log_id


def injury_penalty(res: Resources) -> tuple[int, str] | None:
    if not res.injuries:
        return None
    worst = max(res.injuries, key=lambda i: INJURY_PENALTY[i])
    return INJURY_PENALTY[worst], worst.title()


async def voters_for(store: Store, session: Session, requester_id: int) -> list[int]:
    owners = []
    for c in await store.cast(session):
        if c.counted and c.owner_id != requester_id and c.owner_id not in owners:
            owners.append(c.owner_id)
    return owners


async def post_roll(
    ctx: Ctx,
    *,
    character: Character | None,
    actor: str,
    spec: dice.RollSpec,
    facet: str | None = None,
    secret: bool = False,
    request_id: int | None = None,
    opposed: tuple[str, int] | None = None,
) -> tuple[str, discord.Embed, discord.File | None] | None:
    """Roll, post the result, and handle Inspiration, Momentum, votes, and Consolation.

    A secret roll isn't posted. It returns the text, embed, and dice image, for the caller to show the SG privately.
    """
    from .ui import roll_view

    store = ctx.store
    session = ctx.session
    res = await store.resources(character, session) if character else None

    if facet:
        if character is None:
            raise UserError("Facets need a character with a sheet.")
        if res.inspiration < 1:
            raise UserError(f"{actor} has no Inspiration left to spend on a Facet.")
        rating = character.sheet.facets.get(facet, 0)
        if rating < 1:
            raise UserError(f"{actor}'s {facet.title()} Facet is 0, so it adds nothing.")
        res.inspiration -= 1
        spec.enhancement += rating
        spec.enhancement_notes.append(f"{facet.title()} Facet")

    if spec.momentum:
        if session is None:
            raise UserError("Momentum only exists in a session thread.")
        if secret:
            raise UserError("Secret rolls can't spend Momentum.")
        session = await store.get_session(session.id)
        limit = M.max_spend(session.momentum)
        if spec.momentum > limit:
            raise UserError(f"The pool has {session.momentum} Momentum, so one spend can be at most {limit}.")

    if res is not None and facet:
        await store.save_resources(res)
        await record(ctx, ctx.game, f"{actor} spent 1 Inspiration on the {facet.title()} Facet ({res.inspiration} left).",
                     character_id=character.id)

    payload: dict = {}
    if opposed:
        name, pool = opposed
        npc = dice.roll_pool(pool, 10)
        successes = dice.count_successes(npc, 8)
        payload["opposed"] = {"name": name, "pool": pool, "successes": successes, "dice": npc}
        spec.difficulty = opposed_difficulty(payload["opposed"])

    result = dice.perform(spec)
    payload["result"] = result.to_dict()
    payload["momentum_status"] = "pending" if spec.momentum else None
    if request_id:
        payload["request_id"] = request_id

    roll_id = await store.add_roll(
        game_channel_id=ctx.game.channel_id, channel_id=ctx.channel.id, session=session,
        character_id=character.id if character else None, actor=actor, user_id=ctx.user.id,
        secret=secret, payload=payload,
    )

    vote = None
    if spec.momentum:
        await store.change_momentum(session, -spec.momentum, f"{actor} spends {spec.momentum} on a roll (pending vote)", ctx.user.id)
        voters = await voters_for(store, session, ctx.user.id)
        vote = await store.create_vote(
            session=session, roll_id=roll_id, requester_id=ctx.user.id,
            character_id=character.id if character else None, amount=spec.momentum,
            reason=f"+{spec.momentum} dice on {spec.label}", voters=voters, hours=ctx.game.vote_hours,
        )

    practice = session is None or session.practice
    footer = await momentum_status(store, session)
    plain, embed = render.roll_message(actor, payload, practice=practice, momentum_footer=footer)
    if character and character.sheet.image:
        embed.set_thumbnail(url=character.sheet.image)

    file = await roll_file(ctx.game, payload)
    if secret:
        await record(ctx, ctx.game, f"Secret roll: {plain}", character_id=character.id if character else None, embed=embed)
        return plain, embed, file

    view = roll_view(roll_id, vote_id=vote.id if vote else None,
                     can_spend=bool(session and character and not spec.momentum),
                     can_reroll=bool(character), sg=sg_view_needed(payload))
    extra = {"file": file} if file else {}
    message = await ctx.channel.send(plain, embed=embed, view=view, allowed_mentions=discord.AllowedMentions.none(), **extra)
    await store.update_roll(roll_id, message_id=message.id)
    if vote:
        await store.set_vote_message(vote.id, message.channel.id, message.id)
        if not vote.voters:
            await settle_vote(ctx.bot, vote.id, "passed", note="no other players to ask")
    if spec.difficulty_hidden or opposed:
        await record(ctx, ctx.game, render.sg_outcome_line(actor, payload), character_id=character.id if character else None)
    if not spec.momentum:
        await pay_consolation(ctx.bot, ctx.game, roll_id)
    if session:
        await update_pin(ctx.bot, session)
    return None


async def pay_consolation(bot: "RollerBot", game: Game, roll_id: int) -> None:
    """Add Momentum for a failed or botched roll in a session (p. 73)."""
    store = bot.store
    row = await store.get_roll(roll_id)
    if row is None or row["session_id"] is None or row["consolation_paid"] or row["secret"]:
        return
    session = await store.get_session(row["session_id"])
    if session is None or not session.active:
        return
    import json

    payload = json.loads(row["payload"])
    if payload.get("momentum_status") == "pending":
        return
    result = dice.RollResult.from_dict(payload["result"])
    out = result.outcome(payload.get("momentum_status") == "passed")
    amount = M.consolation(out.failed, out.botch)
    if amount:
        kind = "botch" if out.botch else "failure"
        _, log_id = await add_momentum(bot, game, session, amount, f"{row['actor']}'s {kind}", None)
        payload["consolation"] = amount
        payload["consolation_log_id"] = log_id
        payload.pop("consolation_undone", None)
        await store.update_roll(roll_id, payload=payload, consolation_paid=True)
        await refresh_roll_message(bot, roll_id)
        return
    await store.update_roll(roll_id, consolation_paid=True)


def take_back_consolation(payload: dict) -> int:
    """Remove a roll's Consolation from its payload. Returns how much Momentum to take back out of the pool."""
    paid = payload.pop("consolation", 0)
    payload.pop("consolation_log_id", None)
    if payload.pop("consolation_undone", False):
        return 0
    return paid


def opposed_difficulty(opposed: dict) -> int:
    """An opposed roll's Difficulty: the other side's successes, plus their Enhancement when they rolled one."""
    successes = opposed["successes"]
    enh = opposed.get("enhancement", 0) if successes > 0 else 0
    return max(successes + enh, 1)


async def add_bonus(bot: "RollerBot", roll_id: int, bonuses: list[tuple[str, int]], *, by: str,
                    opponent: bool = False) -> dict:
    """Add Enhancement to a roll after it was rolled. Enhancement never changes the dice, so this
    gives the same result as picking the bonus first. opponent adds it to the other side of an
    opposed roll instead. Returns the updated payload."""
    import json

    store = bot.store
    row = await store.get_roll(roll_id)
    if row is None:
        raise UserError("That roll is gone.")
    payload = json.loads(row["payload"])
    result = dice.RollResult.from_dict(payload["result"])
    status = payload.get("momentum_status")
    before = result.outcome(status == "passed")
    spec = result.spec
    labels = [f"{name} +{value}" for name, value in bonuses]
    if opponent:
        opp = payload.get("opposed")
        if not opp:
            raise UserError("This roll isn't opposed.")
        for (_, value), label in zip(bonuses, labels):
            opp["enhancement"] = opp.get("enhancement", 0) + value
            opp.setdefault("enhancement_notes", []).append(label)
        spec.difficulty = opposed_difficulty(opp)
    else:
        for (_, value), label in zip(bonuses, labels):
            spec.enhancement += value
            spec.enhancement_notes.append(f"{label} added after the roll")
    payload["result"] = result.to_dict()
    after = result.outcome(status == "passed")

    session = await store.get_session(row["session_id"]) if row["session_id"] else None
    game = await store.get_game(row["game_channel_id"])
    repay = False
    if status != "pending":  # a pending vote settles Consolation when it closes
        if before.failed and after.succeeded:
            paid = take_back_consolation(payload)
            if paid and session and session.active:
                await add_momentum(bot, game, session, -paid,
                                   f"{row['actor']}'s Consolation removed: a bonus made the roll a success", None)
        elif before.succeeded and after.failed:
            repay = True
    await store.update_roll(roll_id, payload=payload, **({"consolation_paid": False} if repay else {}))
    await refresh_roll_message(bot, roll_id)
    if repay:
        await pay_consolation(bot, game, roll_id)
        payload = json.loads((await store.get_roll(roll_id))["payload"])
    side = f"the opposition on {row['actor']}'s roll" if opponent else f"{row['actor']}'s roll"
    await record(bot, game, f"{by} added {', '.join(labels)} to {side} after it was rolled.",
                 channel_id=row["channel_id"], character_id=row["character_id"])
    if spec.difficulty_hidden or payload.get("opposed"):
        await record(bot, game, render.sg_outcome_line(row["actor"], payload),
                     channel_id=row["channel_id"], character_id=row["character_id"])
    if session:
        await update_pin(bot, session)
    return payload


async def refresh_roll_message(bot: "RollerBot", roll_id: int, redraw: str | None = None) -> None:
    """Update a posted roll. redraw replaces the dice image: "all", "momentum" (only Momentum dice move), or "none"."""
    from .ui import roll_view
    import json

    store = bot.store
    row = await store.get_roll(roll_id)
    if row is None or row["message_id"] is None:
        return
    payload = json.loads(row["payload"])
    session = await store.get_session(row["session_id"]) if row["session_id"] else None
    practice = bool(row["practice"])
    footer = await momentum_status(store, session)
    plain, embed = render.roll_message(row["actor"], payload, practice=practice, momentum_footer=footer)
    char = await store.get_character(row["character_id"]) if row["character_id"] else None
    if char and char.sheet.image:
        embed.set_thumbnail(url=char.sheet.image)
    vote = await store.vote_for_roll(roll_id)
    status = payload.get("momentum_status")
    view = roll_view(
        roll_id,
        vote_id=vote.id if vote and vote.status == "open" else None,
        can_spend=bool(session and session.active and row["character_id"] and not status),
        can_reroll=bool(row["character_id"]) and not row["rerolled"],
        sg=sg_view_needed(payload),
    )
    channel = bot.get_channel(row["channel_id"])
    if channel is None:
        return
    extra = {}
    if redraw:
        game = await store.get_game(row["game_channel_id"])
        file = await roll_file(game, payload, redraw) if game else None
        if file:
            extra["attachments"] = [file]
    try:
        await channel.get_partial_message(row["message_id"]).edit(content=plain, embed=embed, view=view, **extra)
    except discord.HTTPException:
        log.warning("Couldn't update roll message %s", row["message_id"], exc_info=True)


async def settle_vote(bot: "RollerBot", vote_id: int, status: str, note: str = "") -> None:
    """Close a vote. Rejected spends go back in the pool. Rolls get their final result."""
    import json

    store = bot.store
    vote = await store.get_vote(vote_id)
    if vote is None or vote.status != "open":
        return
    await store.close_vote(vote_id, status)
    session = await store.get_session(vote.session_id)
    game = await store.get_game(session.game_channel_id)
    if status == "rejected":
        await store.change_momentum(session, vote.amount, "rejected spend returned", None, cap_applies=False)
    if vote.roll_id:
        row = await store.get_roll(vote.roll_id)
        payload = json.loads(row["payload"])
        payload["momentum_status"] = status
        await store.update_roll(vote.roll_id, payload=payload)
        # A passed vote keeps the same picture. A rejected one crosshatches and dims the Momentum dice.
        await refresh_roll_message(bot, vote.roll_id, redraw="none" if status == "rejected" else None)
        await pay_consolation(bot, game, vote.roll_id)
        if payload.get("result", {}).get("spec", {}).get("difficulty_hidden"):
            await record(bot, game, "With the vote settled: " + render.sg_outcome_line(row["actor"], payload),
                         channel_id=row["channel_id"], character_id=row["character_id"])
    elif vote.channel_id and vote.message_id:
        channel = bot.get_channel(vote.channel_id)
        if channel:
            try:
                await channel.get_partial_message(vote.message_id).edit(
                    content=render.vote_text(vote, status, note), view=None,
                    allowed_mentions=discord.AllowedMentions.none())
            except discord.HTTPException:
                pass
    await update_pin(bot, session)
    word = "passed" if status == "passed" else "was rejected"
    await record(bot, game, f"Momentum vote {word}: {vote.amount} for {vote.reason}." + (f" ({note})" if note else ""),
                 channel_id=session.thread_id, character_id=vote.character_id)


def describe_resources(char: Character, res: Resources) -> str:
    sheet = char.sheet
    track = sheet.injury_track()
    filled = list(res.injuries)
    boxes = []
    for level in track:
        if level in filled:
            filled.remove(level)
            boxes.append(f"■ {level.title()} +{INJURY_PENALTY[level]}")
        else:
            boxes.append(f"□ {level.title()} +{INJURY_PENALTY[level]}")
    lines = [f"Inspiration {res.inspiration}/{sheet.inspiration}", "Injuries: " + ", ".join(boxes)]
    if res.taken_out:
        lines.append("Taken Out")
    return "\n".join(lines)


def trait_label(key: str, sheet) -> str:
    if key.startswith("path:"):
        p = sheet.path(key[5:])
        return p.name if p else key[5:]
    return display(key)
