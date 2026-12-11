"""How rolls and trackers look in Discord."""
from __future__ import annotations

import discord

from .dice import Outcome, RollResult, format_chains

COLOR_SUCCESS = discord.Color.green()
COLOR_FAIL = discord.Color.red()
COLOR_PENDING = discord.Color.gold()
COLOR_HIDDEN = discord.Color.blurple()


def _opposed_enhancement(o: dict) -> str:
    if not o.get("enhancement"):
        return ""
    notes = o.get("enhancement_notes") or []
    return f", Enhancement {o['enhancement']}" + (f" ({', '.join(notes)})" if notes else "")


def _plural(n: int) -> str:
    return f"{n} success{'es' if n != 1 else ''}"


def heading(out: Outcome, hidden_difficulty: bool = False) -> str:
    """The result in a word or two: the degree of success, Failure, or Botch. With a hidden Difficulty, the count."""
    if hidden_difficulty:
        return _plural(out.total)
    if out.succeeded:
        return f"{out.degree} success"
    return "Botch" if out.botch else "Failure"


def math_line(out: Outcome, hidden_difficulty: bool = False) -> str:
    text = _plural(out.dice_successes)
    if out.enhancement_applied:
        text += f" + {out.enhancement_applied} Enhancement = {out.total}"
    if hidden_difficulty:
        return text
    text += f" vs Difficulty {out.difficulty}"
    if out.botch:
        text += ", with a 1"
    return text


def extras(out: Outcome, hidden_difficulty: bool = False, hint: bool = False) -> list[str]:
    """What else the result means, one item each. hint adds what extra successes can buy."""
    if hidden_difficulty:
        return ["The Difficulty is hidden. The SG has the result."]
    items = []
    if out.succeeded:
        if out.leftover:
            text = f"{out.leftover} extra {'success' if out.leftover == 1 else 'successes'} to spend"
            if hint:
                text += ", like on a Stunt to complicate, enhance, or defend"  # the three basic Stunts (p. 72)
            items.append(text)
        comps = ", ".join(f"+{c}" for c in out.complications)
        word = "Complication" if len(out.complications) == 1 else "Complications"
        if out.complications and not out.complications_bought:
            items.append(f"Not enough left to buy off {word} {comps}")
        elif out.complications:
            items.append(f"{word} {comps} bought off")
    return items


def result_block(out: Outcome, hidden_difficulty: bool = False, more: list[str] | None = None) -> str:
    """A result as Discord markdown: a big heading, the math under it, then a short list."""
    lines = [f"## {heading(out, hidden_difficulty)}"]
    if not (hidden_difficulty and not out.enhancement_applied):  # a hidden count with nothing added says it all
        lines.append(math_line(out, hidden_difficulty))
    lines += [f"• {item}" for item in extras(out, hidden_difficulty, hint=True) + list(more or [])]
    return "\n".join(lines)


def outcome_line(out: Outcome, hidden_difficulty: bool = False) -> str:
    """The result on one line, result first, for history lists and the game's log."""
    text = f"{heading(out, hidden_difficulty)}: {math_line(out, hidden_difficulty)}"
    rest = extras(out, hidden_difficulty)
    return text + (". " + ". ".join(rest) if rest else "")


def roll_message(actor: str, payload: dict, *, practice: bool, momentum_footer: str | None) -> tuple[str, discord.Embed]:
    """Returns (plain text line, embed) for a roll."""
    result = RollResult.from_dict(payload["result"])
    spec = result.spec
    status = payload.get("momentum_status")  # None, pending, passed, rejected
    hidden = spec.difficulty_hidden
    tag = "[practice] " if practice else ""
    header = f"{actor} · {spec.label} · {spec.pool} dice"

    if status == "pending":
        without, with_m = result.outcome(False), result.outcome(True)
        plain = (f"{tag}{actor}: {heading(without, hidden)} without Momentum, {heading(with_m, hidden)} with "
                 f"{spec.momentum} Momentum, pending a vote. {spec.label}, {spec.pool} dice")
        block = "\n".join([
            "## Waiting on a Momentum vote",
            f"Without Momentum: **{heading(without, hidden)}**",
            math_line(without, hidden) + "".join(f" · {x}" for x in extras(without, hidden)),
            f"With {spec.momentum} Momentum: **{heading(with_m, hidden)}**",
            math_line(with_m, hidden) + "".join(f" · {x}" for x in extras(with_m, hidden)),
        ])
        color = COLOR_PENDING
    else:
        final = result.outcome(status == "passed")
        more = []
        if status == "passed":
            more.append(f"Includes {spec.momentum} Momentum dice")
        elif status == "rejected":
            more.append("Momentum rejected, so its dice don't count")
        if payload.get("consolation") and not payload.get("consolation_undone"):
            more.append(f"+{payload['consolation']} Momentum to the pool")
        summary = heading(final, hidden) if hidden else f"{heading(final)} ({final.total} vs Difficulty {final.difficulty})"
        plain = f"{tag}{actor}: {summary}, {spec.label}, {spec.pool} dice"
        if status == "passed":
            plain += f" + {spec.momentum} Momentum"
        if hidden:
            plain += ". The SG has the result."
        block = result_block(final, hidden, more)
        color = COLOR_HIDDEN if hidden else (COLOR_SUCCESS if final.succeeded else COLOR_FAIL)

    embed = discord.Embed(title=f"🎲 {header}", color=color)
    embed.description = (f"*{spec.note}*\n" if spec.note else "") + block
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
        details.append(f"opposed by {o['name']}: {o['successes']} successes from {o['pool']} dice"
                       + _opposed_enhancement(o))
    if details:
        embed.add_field(name="Bonuses", value="\n".join(details), inline=False)

    footer = []
    if momentum_footer:
        footer.append(momentum_footer)
    if practice:
        footer.append("practice")
    if footer:
        embed.set_footer(text=" · ".join(footer))
    return plain, embed


def sg_outcome_line(actor: str, payload: dict) -> str:
    """The full outcome on one line, for the game's log when the Difficulty is hidden."""
    result = RollResult.from_dict(payload["result"])
    status = payload.get("momentum_status")
    if status == "pending":
        return (f"{actor}: {outcome_line(result.outcome(False))} without Momentum. "
                f"{outcome_line(result.outcome(True))} with Momentum.")
    return f"{actor}: {outcome_line(result.outcome(status == 'passed'))}"


def sg_details(payload: dict) -> str:
    """The SG's private view of a roll, laid out like the roll card, with nothing hidden."""
    result = RollResult.from_dict(payload["result"])
    status = payload.get("momentum_status")
    more = []
    if payload.get("opposed"):
        o = payload["opposed"]
        more.append(f"Opposed by {o['name']}: {o['pool']} dice, {_plural(o['successes'])} "
                    f"{format_chains(o['dice'], 8)}" + _opposed_enhancement(o))
    if payload.get("consolation"):
        more.append("Consolation undone" if payload.get("consolation_undone")
                    else f"+{payload['consolation']} Momentum to the pool as Consolation")
    if status == "pending":
        without, with_m = result.outcome(False), result.outcome(True)
        lines = ["## Waiting on a Momentum vote",
                 f"Without Momentum: **{heading(without)}**", math_line(without),
                 f"With Momentum: **{heading(with_m)}**", math_line(with_m)]
        lines += [f"• {m}" for m in more]
        return "\n".join(lines)
    return result_block(result.outcome(status == "passed"), False, more)


def vote_text(vote, settled: str | None = None, note: str = "") -> str:
    """A Momentum vote's post: what it's for, then who's approved, who's left, and when silence counts as yes."""
    if settled:
        head = f"## Spent {vote.amount} Momentum" if settled == "passed" else "## Momentum spend rejected"
        lines = [head, f"{vote.reason}, asked by <@{vote.requester_id}>"]
        if settled != "passed":
            lines.append(f"• {vote.amount} Momentum went back in the pool")
        if note:
            lines.append(f"• {note[0].upper() + note[1:]}")
        return "\n".join(lines)
    lines = [f"## Spend {vote.amount} Momentum?", f"{vote.reason}, asked by <@{vote.requester_id}>"]
    approved = [int(k) for k, yes in vote.ballots.items() if yes]
    if approved:
        lines.append("• Approved: " + ", ".join(f"<@{v}>" for v in approved))
    waiting = vote.missing()
    if waiting:
        lines.append("• Waiting on: " + ", ".join(f"<@{v}>" for v in waiting))
        lines.append(f"• Silence counts as yes <t:{int(vote.deadline)}:R>")
    return "\n".join(lines)


def momentum_text(pool: int, cap: int) -> str:
    return f"Momentum {pool}/{cap}"
