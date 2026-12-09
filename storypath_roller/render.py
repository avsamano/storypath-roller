"""How rolls and trackers look in Discord."""
from __future__ import annotations

import discord

from .dice import Outcome, RollResult, format_chains

COLOR_SUCCESS = discord.Color.green()
COLOR_FAIL = discord.Color.red()
COLOR_PENDING = discord.Color.gold()
COLOR_HIDDEN = discord.Color.blurple()


def outcome_line(out: Outcome, hidden_difficulty: bool = False) -> str:
    parts = [f"{out.dice_successes} success{'es' if out.dice_successes != 1 else ''}"]
    if out.enhancement_applied:
        parts[0] = f"{out.dice_successes} + {out.enhancement_applied} Enhancement = {out.total}"
    if hidden_difficulty:
        return f"{parts[0]}. The SG has the result."
    text = f"{parts[0]} vs Difficulty {out.difficulty}"
    if out.succeeded:
        text += f". {out.degree} success"
        if out.leftover:
            text += f", {out.leftover} extra to spend"
        if out.complications and not out.complications_bought:
            text += f". Not enough left to buy off Complications {'+' + ', +'.join(map(str, out.complications))}"
        elif out.complications:
            text += ", Complications bought off"
    elif out.botch:
        text += ". Botch"
    else:
        text += ". Failure"
    return text


def roll_message(actor: str, payload: dict, *, practice: bool, momentum_footer: str | None) -> tuple[str, discord.Embed]:
    """Returns (plain text line, embed) for a roll."""
    result = RollResult.from_dict(payload["result"])
    spec = result.spec
    status = payload.get("momentum_status")  # None, pending, passed, rejected
    hidden = spec.difficulty_hidden
    tag = "[practice] " if practice else ""
    header = f"{actor} · {spec.label} · {spec.pool} dice"

    if status == "pending":
        without = result.outcome(False)
        with_m = result.outcome(True)
        plain = (
            f"{tag}{actor} rolled {spec.label} ({spec.pool} dice). Without Momentum: {outcome_line(without, hidden)} "
            f"With {spec.momentum} Momentum, pending a vote: {outcome_line(with_m, hidden)}"
        )
        final = None
        color = COLOR_PENDING
    else:
        final = result.outcome(status == "passed")
        plain = f"{tag}{actor} rolled {spec.label} ({spec.pool} dice"
        if status == "passed":
            plain += f" + {spec.momentum} Momentum"
        plain += f"): {outcome_line(final, hidden)}"
        color = COLOR_HIDDEN if hidden else (COLOR_SUCCESS if final.succeeded else COLOR_FAIL)

    embed = discord.Embed(title=f"🎲 {header}", color=color)
    if spec.note:
        embed.description = f"*{spec.note}*"
    if payload.get("reroll_of"):
        old = payload["reroll_of"]
        embed.add_field(
            name=f"Rerolled with {payload.get('reroll_edge') or 'an Edge'}",
            value=f"~~{format_chains(old['base'], spec.target)}~~",
            inline=False,
        )
    embed.add_field(name="Dice", value=format_chains(result.base, spec.target), inline=False)
    if spec.momentum and status in ("pending", "passed", "rejected"):
        label = {"pending": "pending vote", "passed": "approved", "rejected": "rejected"}[status]
        dice_text = format_chains(result.momentum_dice, spec.target)
        if status == "rejected":
            dice_text = f"~~{dice_text}~~"
        embed.add_field(name=f"Momentum dice ({spec.momentum}, {label})", value=dice_text, inline=False)

    details = []
    if spec.enhancement:
        details.append(f"Enhancement {spec.enhancement}" + (f" ({', '.join(spec.enhancement_notes)})" if spec.enhancement_notes else ""))
    if spec.complications:
        details.append("Complications " + ", ".join(f"+{c}" for c in spec.complications)
                       + (f" ({', '.join(spec.complication_notes)})" if spec.complication_notes else ""))
    if spec.again != 10:
        details.append(f"{spec.again}-again")
    if spec.target != 8:
        details.append(f"target number {spec.target}")
    if payload.get("opposed"):
        o = payload["opposed"]
        details.append(f"opposed by {o['name']}: {o['successes']} successes from {o['pool']} dice")
    if details:
        embed.add_field(name="Bonuses and penalties", value="\n".join(details), inline=False)

    if status == "pending":
        embed.add_field(name="Without Momentum", value=outcome_line(result.outcome(False), hidden), inline=False)
        embed.add_field(name="With Momentum", value=outcome_line(result.outcome(True), hidden), inline=False)
    else:
        embed.add_field(name="Result", value=outcome_line(final, hidden), inline=False)

    footer = []
    if momentum_footer:
        footer.append(momentum_footer)
    if practice:
        footer.append("practice")
    if footer:
        embed.set_footer(text=" · ".join(footer))
    return plain, embed


def sg_outcome_line(actor: str, payload: dict) -> str:
    """The full outcome, for the SG log when the Difficulty is hidden."""
    result = RollResult.from_dict(payload["result"])
    status = payload.get("momentum_status")
    if status == "pending":
        return (f"{actor}: without Momentum {outcome_line(result.outcome(False))}. "
                f"With Momentum {outcome_line(result.outcome(True))}.")
    return f"{actor}: {outcome_line(result.outcome(status == 'passed'))}"


def momentum_text(pool: int, cap: int) -> str:
    return f"Momentum {pool}/{cap}"
