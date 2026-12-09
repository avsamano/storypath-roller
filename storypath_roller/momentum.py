"""Momentum pool math (Trinity Continuum Core Rulebook p. 73)."""
from __future__ import annotations

FAILURE_MOMENTUM = 1
BOTCH_MOMENTUM = 2
TAKEN_OUT_MOMENTUM = 3  # p. 107


def starting_pool(players: int) -> int:
    """Players start each game with Momentum equal to the number of players."""
    return max(players, 0)


def cap(players: int) -> int:
    """The pool holds at most three times the number of players."""
    return max(players, 0) * 3


def max_spend(pool: int) -> int:
    """A player can spend up to half of the available Momentum at once."""
    return max(pool, 0) // 2


def add(pool: int, amount: int, players: int) -> int:
    """Add Momentum without passing the cap. A pool already over a lowered cap isn't cut."""
    limit = cap(players)
    if pool >= limit:
        return pool
    return min(pool + amount, limit)


def consolation(failed: bool, botch: bool) -> int:
    if botch:
        return BOTCH_MOMENTUM
    if failed:
        return FAILURE_MOMENTUM
    return 0
