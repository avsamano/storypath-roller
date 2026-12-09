"""Shared game actions used by commands and buttons."""
from __future__ import annotations

import logging
from dataclasses import dataclass
from typing import TYPE_CHECKING

import discord

from . import dice, momentum as M, render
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
        raise UserError("This channel has no game yet. Its SG can start one with /game setup.")
    session = None
    if isinstance(interaction.channel, discord.Thread):
        session = await bot.store.active_session(interaction.channel.id)
    return Ctx(bot, bot.store, game, campaign, interaction.channel, session, interaction.user,
               is_sg(interaction.user, campaign))


def require_sg(ctx: Ctx) -> None:
    if not ctx.sg:
        raise UserError("Only this campaign's SG can do that. The SG is whoever has Manage Threads in this channel's own permissions.")


def require_session(ctx: Ctx) -> Session:
    if ctx.session is None:
        raise UserError("There's no session in this thread. The SG can start one with /session start or /session practice.")
    return ctx.session


async def pick_character(ctx: Ctx, name: str | None, *, for_roll: bool = True) -> Character:
    """Find the named character, or the user's only playable character."""
    store = ctx.store
    if name:
        char = await store.find_character(ctx.game.channel_id, name)
        if char is None:
            raise UserError(f"No character called {name} in this game.")
    else:
        mine = [c for c in await store.owned(ctx.game.channel_id, ctx.user.id) if c.status == "active"]
        if len(mine) == 1:
            char = mine[0]
        elif not mine:
            raise UserError("You don't have an active character in this game. Import one with /sheet import.")
        else:
            raise UserError("You have more than one character here. Pick one with the character option.")
    if char.owner_id != ctx.user.id and not ctx.sg:
        raise UserError(f"{char.sheet.roll_name} isn't your character.")
    if for_roll and char.status in ("away", "retired", "dead") and not ctx.sg:
        raise UserError(f"{char.sheet.roll_name} is {char.status} and can't roll. The SG can change that with /roster.")
    if for_roll and char.status == "npc" and not ctx.sg:
        raise UserError(f"{char.sheet.roll_name} is an NPC. Only the SG rolls for NPCs.")
    return char


async def sg_log(ctx_or_bot, game: Game, content: str = "", **kwargs) -> discord.Message | None:
    bot = ctx_or_bot.bot if isinstance(ctx_or_bot, Ctx) else ctx_or_bot
    if not game.sg_log_channel_id:
        return None
    channel = bot.get_channel(game.sg_log_channel_id)
    if channel is None:
        try:
            channel = await bot.fetch_channel(game.sg_log_channel_id)
        except discord.HTTPException:
            log.warning("SG log channel %s is missing", game.sg_log_channel_id)
            return None
    try:
        return await channel.send(content, allowed_mentions=discord.AllowedMentions.none(), **kwargs)
    except discord.HTTPException:
        log.warning("Couldn't post to SG log %s", game.sg_log_channel_id, exc_info=True)
        return None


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


async def add_momentum(bot: "RollerBot", game: Game, session: Session, delta: int, reason: str, user_id: int | None,
                       *, undo: bool = True) -> int:
    """Change the pool, update the tracker, and post an Undo button to the SG log."""
    from .ui import UndoLogButton

    new, changed = await bot.store.change_momentum(session, delta, reason, user_id)
    if changed:
        await update_pin(bot, session)
        if undo:
            log_id = await bot.store.last_log_id(session.id)
            view = discord.ui.View(timeout=None)
            view.add_item(UndoLogButton(log_id))
            sign = "+" if changed > 0 else ""
            await sg_log(bot, game, f"<#{session.thread_id}>: Momentum {sign}{changed} ({reason}). Pool is now {new}.", view=view)
    return new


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
) -> None:
    """Roll, post the result, and handle Inspiration, Momentum, votes, and Consolation."""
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
        await sg_log(ctx, ctx.game, f"{actor} spent 1 Inspiration on the {facet.title()} Facet ({res.inspiration} left).")

    payload: dict = {}
    if opposed:
        name, pool = opposed
        npc = dice.roll_pool(pool, 10)
        successes = dice.count_successes(npc, 8)
        spec.difficulty = max(successes, 1)
        payload["opposed"] = {"name": name, "pool": pool, "successes": successes, "dice": npc}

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

    if secret:
        await sg_log(ctx, ctx.game, f"Secret roll in <#{ctx.channel.id}>: {plain}", embed=embed)
        return

    view = roll_view(roll_id, vote_id=vote.id if vote else None,
                     can_spend=bool(session and character and not spec.momentum),
                     can_reroll=bool(character))
    message = await ctx.channel.send(plain, embed=embed, view=view, allowed_mentions=discord.AllowedMentions.none())
    await store.update_roll(roll_id, message_id=message.id)
    if vote:
        await store.set_vote_message(vote.id, message.channel.id, message.id)
        if not vote.voters:
            await settle_vote(ctx.bot, vote.id, "passed", note="no other players to ask")
    if spec.difficulty_hidden or opposed:
        await sg_log(ctx, ctx.game, f"<#{ctx.channel.id}> {render.sg_outcome_line(actor, payload)}")
    if not spec.momentum:
        await pay_consolation(ctx.bot, ctx.game, roll_id)
    if session:
        await update_pin(ctx.bot, session)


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
        await add_momentum(bot, game, session, amount, f"{row['actor']}'s {kind}", None)
        payload["consolation"] = amount
        await store.update_roll(roll_id, payload=payload)
    await store.update_roll(roll_id, consolation_paid=True)


async def refresh_roll_message(bot: "RollerBot", roll_id: int) -> None:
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
    vote = await store.vote_for_roll(roll_id)
    status = payload.get("momentum_status")
    view = roll_view(
        roll_id,
        vote_id=vote.id if vote and vote.status == "open" else None,
        can_spend=bool(session and session.active and row["character_id"] and not status),
        can_reroll=bool(row["character_id"]) and not row["rerolled"],
    )
    channel = bot.get_channel(row["channel_id"])
    if channel is None:
        return
    try:
        await channel.get_partial_message(row["message_id"]).edit(content=plain, embed=embed, view=view)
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
        await refresh_roll_message(bot, vote.roll_id)
        await pay_consolation(bot, game, vote.roll_id)
        if json.loads(row["payload"]).get("result", {}).get("spec", {}).get("difficulty_hidden"):
            await sg_log(bot, game, render.sg_outcome_line(row["actor"], payload))
    elif vote.channel_id and vote.message_id:
        channel = bot.get_channel(vote.channel_id)
        if channel:
            word = "approved" if status == "passed" else "rejected"
            try:
                await channel.get_partial_message(vote.message_id).edit(
                    content=f"Momentum spend {word}: {vote.amount} for {vote.reason}." + (f" ({note})" if note else ""),
                    view=None,
                )
            except discord.HTTPException:
                pass
    await update_pin(bot, session)
    word = "passed" if status == "passed" else "was rejected"
    await sg_log(bot, game, f"<#{session.thread_id}>: Momentum vote {word}: {vote.amount} for {vote.reason}." + (f" ({note})" if note else ""))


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
