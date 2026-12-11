"""Storypath dice rules from the Trinity Continuum Core Rulebook.

Page references are to the printed core book.
"""
from __future__ import annotations

import random
import secrets
from dataclasses import dataclass, field

_system_rng = secrets.SystemRandom()

# A die that keeps exploding is capped so a broken random source can't loop forever.
MAX_CHAIN = 50
MAX_POOL = 60

DEGREES = ["Basic", "Competent", "Well Done", "Amazing", "Sublime"]  # p. 72

TARGET_BY_TIER = {  # p. 70
    "mundane": 8,
    "talent": 8,
    "psion": 8,
    "proxy": 7,
    "nova": 7,
    "aberrant": 7,
}


def d10(rng: random.Random | None = None) -> int:
    return (rng or _system_rng).randint(1, 10)


def roll_pool(size: int, again: int = 10, rng: random.Random | None = None) -> list[list[int]]:
    """Roll `size` d10s. Each entry is a chain: the first face, then any rerolls from N-again (p. 70)."""
    size = max(0, min(size, MAX_POOL))
    chains: list[list[int]] = []
    for _ in range(size):
        chain = [d10(rng)]
        while chain[-1] >= again and len(chain) < MAX_CHAIN:
            chain.append(d10(rng))
        chains.append(chain)
    return chains


def count_successes(chains: list[list[int]], target: int = 8) -> int:
    return sum(1 for chain in chains for face in chain if face >= target)


def has_one(chains: list[list[int]]) -> bool:
    return any(chain[0] == 1 for chain in chains)


def degree_label(leftover: int) -> str:
    return DEGREES[min(max(leftover, 0), len(DEGREES) - 1)]


@dataclass
class Outcome:
    dice_successes: int
    enhancement_applied: int
    total: int
    difficulty: int
    complications: list[int]
    succeeded: bool
    botch: bool
    leftover: int  # after Difficulty, and after Complications when all are bought off
    complications_bought: bool
    degree: str | None  # None on a failure

    @property
    def failed(self) -> bool:
        return not self.succeeded


def resolve(
    dice_successes: int,
    any_one: bool,
    enhancement: int = 0,
    difficulty: int = 1,
    complications: list[int] | None = None,
) -> Outcome:
    """Apply Enhancement, Difficulty, and Complications to a dice result (pp. 69-73)."""
    complications = [c for c in (complications or []) if c > 0]
    # Enhancement only counts when the dice rolled at least one success (p. 71).
    applied = enhancement if dice_successes > 0 else 0
    total = dice_successes + applied
    difficulty = max(difficulty, 0)
    succeeded = total >= difficulty and total > 0 if difficulty > 0 else True
    botch = dice_successes == 0 and any_one  # p. 73
    leftover = total - difficulty
    bought = False
    if succeeded:
        need = sum(complications)
        if leftover >= need:
            leftover -= need
            bought = True
        degree = degree_label(leftover)
    else:
        degree = None
        leftover = 0
    return Outcome(
        dice_successes=dice_successes,
        enhancement_applied=applied,
        total=total,
        difficulty=difficulty,
        complications=complications,
        succeeded=succeeded,
        botch=botch and not succeeded,
        leftover=leftover,
        complications_bought=bought or not complications,
        degree=degree,
    )


@dataclass
class RollSpec:
    """Everything needed to roll and describe one Storypath roll."""

    label: str  # "Presence + Persuasion"
    pool: int  # dice from traits plus extra dice
    target: int = 8
    again: int = 10
    enhancement: int = 0
    enhancement_notes: list[str] = field(default_factory=list)
    difficulty: int = 1
    difficulty_hidden: bool = False
    complications: list[int] = field(default_factory=list)
    complication_notes: list[str] = field(default_factory=list)
    momentum: int = 0
    note: str = ""
    skill: str = ""  # the Skill or Path key rolled, so bonuses added later can be checked

    def to_dict(self) -> dict:
        return self.__dict__.copy()

    @classmethod
    def from_dict(cls, data: dict) -> "RollSpec":
        return cls(**data)


@dataclass
class RollResult:
    spec: RollSpec
    base: list[list[int]]
    momentum_dice: list[list[int]] = field(default_factory=list)

    def outcome(self, with_momentum: bool) -> Outcome:
        chains = self.base + (self.momentum_dice if with_momentum else [])
        return resolve(
            count_successes(chains, self.spec.target),
            has_one(chains),
            self.spec.enhancement,
            self.spec.difficulty,
            self.spec.complications,
        )

    def to_dict(self) -> dict:
        return {"spec": self.spec.to_dict(), "base": self.base, "momentum_dice": self.momentum_dice}

    @classmethod
    def from_dict(cls, data: dict) -> "RollResult":
        return cls(RollSpec.from_dict(data["spec"]), data["base"], data.get("momentum_dice", []))


def perform(spec: RollSpec, rng: random.Random | None = None) -> RollResult:
    base = roll_pool(spec.pool, spec.again, rng)
    momentum = roll_pool(spec.momentum, spec.again, rng) if spec.momentum else []
    return RollResult(spec, base, momentum)


def add_momentum_dice(result: RollResult, amount: int, rng: random.Random | None = None) -> RollResult:
    """Spend Momentum after the roll (p. 73)."""
    result.spec.momentum = amount
    result.momentum_dice = roll_pool(amount, result.spec.again, rng)
    return result


def format_chains(chains: list[list[int]], target: int = 8) -> str:
    parts = []
    for chain in chains:
        text = "→".join(str(face) for face in chain)
        parts.append(f"[{text}]")
    return " ".join(parts) if parts else "(no dice)"
