"""Animated dice for roll posts.

The dice are already rolled. This only draws them: flat d10s that tumble and land on their real faces.
Successes glow, 1s turn red, a die that explodes bursts and its bonus die drops in beside it, and
Momentum dice are amber.
"""
from __future__ import annotations

import io
import math
import random
from dataclasses import dataclass
from importlib import resources as pkg

from PIL import Image, ImageChops, ImageDraw, ImageFont

SS = 2  # draw at double size, then shrink, for smooth edges
DIE = 76  # die height in pixels
GAP = 16
PAD = 32  # room for a burst or glow on a die at the edge
CAPTION = 40
PER_ROW = 5  # most dice on a row, so the picture stays narrow enough to show large on a phone
GLIDE = 10  # frames a die takes to move to its new spot, about 0.7 seconds
CASCADE = 1  # frames between one die starting to move and the next, when several move at once
LINGER = 0.35  # how strongly an exploded die's burst stays behind it once the animation is done
FRAME_MS = 70
# Discord loops GIFs, so the result stays up for ten minutes before the dice roll again. Some viewers cut a
# single long frame short, so the pause is many one-second frames instead.
HOLD_FRAME_MS = 1000
HOLD_FRAMES = 600

BG = (16, 24, 44)
GRID = (24, 36, 62)
TEAL = (22, 128, 140)
TEAL_DARK = (12, 84, 96)
TEAL_GLOW = (90, 225, 235)
AMBER_FACE = (176, 112, 24)
AMBER_DARK = (118, 72, 14)
AMBER_GLOW = (255, 200, 90)
DIM = (52, 66, 92)
DIM_DARK = (36, 46, 68)
RED = (226, 72, 72)
WHITE = (240, 246, 250)
MUTED = (150, 164, 186)
HATCH_GRAY = (92, 110, 142)  # crosshatching on a rejected Momentum die that failed
NUMBER_GOLD = (240, 205, 135)  # the number on a rejected Momentum success
REJECTED = 0.25  # how much of its color a rejected Momentum die keeps
BURST = (255, 170, 40)
BURST_CORE = (255, 226, 120)

OUTLINE = [(0, -1), (0.92, -0.18), (0.78, 0.38), (0, 0.98), (-0.78, 0.38), (-0.92, -0.18)]
FACE = [(0, -1), (0.56, 0.02), (0, 0.62), (-0.56, 0.02)]

_fonts: dict[int, ImageFont.FreeTypeFont] = {}


def _font(size: int) -> ImageFont.FreeTypeFont:
    if size not in _fonts:
        path = pkg.files("storypath_roller").joinpath("data/fonts/DejaVuSans-Bold.ttf")
        with pkg.as_file(path) as p:
            _fonts[size] = ImageFont.truetype(str(p), size)
    return _fonts[size]


@dataclass
class _Die:
    value: int
    momentum: bool
    bonus: bool  # came from an explosion
    explodes: bool  # this die triggered a bonus die
    start: int
    settle: int
    spin: float
    burst: int = -100  # when this die's explosion bursts, for a die that explodes
    room: int = -100  # when the dice beside a bonus die start sliding apart to make room for it
    wrap: int = -100  # when a bonus die starts counting toward its row, which can push dice to the next row
    chain: tuple = ()  # which rolled die this one belongs to, with its bonus dice
    row: int = 0  # the row this die sits on, decided once from the final dice so it never changes
    group: int = 0  # whose roll this is, when one picture shows several, like initiative
    room_len: int = 4  # how many frames that takes


def _rows_for(sizes: list[int], cap: int) -> list[int]:
    """The row for each die, given each chain's final size, in order.

    Chains stay together on a row. The bot uses as few rows as it can, then spreads the dice across them as
    evenly as it can, so 8 dice make rows of 4 and 4, not 5 and 3. Only a chain longer than a row splits.
    """
    if not sizes:
        return []
    if any(size > cap for size in sizes):
        rows, row, used = [], 0, 0
        for size in sizes:
            if used and used + min(size, cap) > cap:
                row, used = row + 1, 0
            for _ in range(size):
                if used >= cap:
                    row, used = row + 1, 0
                rows.append(row)
                used += 1
        return rows
    # Fewest rows: fill each row in turn.
    count, used = 1, 0
    for size in sizes:
        if used + size > cap:
            count, used = count + 1, 0
        used += size
    # Most even: with the row count fixed, the smallest sum of squared row lengths is the most even split.
    n = len(sizes)
    total = [0]
    for size in sizes:
        total.append(total[-1] + size)
    inf = float("inf")
    best = [[inf] * (n + 1) for _ in range(count + 1)]
    cut = [[0] * (n + 1) for _ in range(count + 1)]
    best[0][0] = 0
    for r in range(1, count + 1):
        for i in range(1, n + 1):
            for j in range(i - 1, -1, -1):
                length = total[i] - total[j]
                if length > cap:
                    break
                value = best[r - 1][j] + length * length
                if value < best[r][i]:
                    best[r][i], cut[r][i] = value, j
    chain_row = [0] * n
    i = n
    for r in range(count, 0, -1):
        j = cut[r][i]
        for c in range(j, i):
            chain_row[c] = r - 1
        i = j
    return [chain_row[c] for c, size in enumerate(sizes) for _ in range(size)]


def _clear_path_order(movers: list[int], start, end) -> list[int]:
    """Order dice so each one moves into a spot that's already clear.

    A die can go once no die still waiting to move sits where it's headed. Among those, the lowest and then
    rightmost goes first, since bonus dice push the others right and down. Each die moves only once.
    """
    waiting = list(movers)
    order = []
    near = DIE * 0.9
    while waiting:
        def clear(i):
            ex, ey = end[i]
            return all(abs(ex - start[j][0]) >= near or abs(ey - start[j][1]) >= near for j in waiting if j != i)
        ready = [i for i in waiting if clear(i)] or waiting
        pick = max(ready, key=lambda i: (end[i][1], end[i][0]))
        order.append(pick)
        waiting.remove(pick)
    return order


def _ease(p: float) -> float:
    return 1 - (1 - p) ** 3


def _mix(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3))


def _shape(points, cx, cy, r, angle):
    ca, sa = math.cos(angle), math.sin(angle)
    return [(cx + (x * ca - y * sa) * r, cy + (x * sa + y * ca) * r) for x, y in points]


def _burst(d, cx, cy, r, points=10, inner=0.5, angle=0.0, fade=1.0):
    pts = []
    for k in range(points * 2):
        rad = r if k % 2 == 0 else r * inner
        a = angle + k * math.pi / points
        pts.append((cx + math.cos(a) * rad, cy + math.sin(a) * rad))
    d.polygon(pts, fill=_mix(BG, BURST, fade))
    d.polygon([(cx + (x - cx) * 0.55, cy + (y - cy) * 0.55) for x, y in pts], fill=_mix(BG, BURST_CORE, fade))


def _hatch(img, shape, color, step, width):
    """Crosshatch the inside of a shape."""
    x0, y0 = int(min(x for x, _ in shape)) - 2, int(min(y for _, y in shape)) - 2
    w, h = int(max(x for x, _ in shape)) + 3 - x0, int(max(y for _, y in shape)) + 3 - y0
    inside = Image.new("L", (w, h), 0)
    ImageDraw.Draw(inside).polygon([(x - x0, y - y0) for x, y in shape], fill=255)
    lines = Image.new("L", (w, h), 0)
    d = ImageDraw.Draw(lines)
    for x in range(-h, w + h, step):
        d.line([(x, h), (x + h, 0)], fill=255, width=width)
        d.line([(x, 0), (x + h, h)], fill=255, width=width)
    img.paste(color, (x0, y0), ImageChops.multiply(lines, inside))


def _draw_die(img, cx, cy, r, value, *, momentum, state, angle=0.0, glow=0.0, rejected=False):
    """state is "rolling", "success", "one", or "fail". Momentum dice always have an amber edge. A rejected
    one keeps the colors of its result, but it's crosshatched instead of filled in, and dimmed."""
    d = ImageDraw.Draw(img)
    lit = state in ("rolling", "success")
    if lit:
        body, face, text = (AMBER_DARK, AMBER_FACE, WHITE) if momentum else (TEAL_DARK, TEAL, WHITE)
    else:
        body, face, text = DIM_DARK, DIM, RED if state == "one" else MUTED
    glow_color = AMBER_GLOW if momentum else TEAL_GLOW
    if momentum:
        edge = AMBER_GLOW if lit else AMBER_FACE
    else:
        edge = {"success": TEAL_GLOW, "rolling": WHITE, "one": RED}.get(state, MUTED)
    outline = _shape(OUTLINE, cx, cy, r, angle)
    front = _shape(FACE, cx, cy, r, angle)
    stroke, stroke_color = 0, None
    if rejected:
        def dim(color, strength=1.0):
            return _mix(BG, color, strength * REJECTED)

        stroke, stroke_color = 3 * SS, dim(body, 0.5)
        d.polygon(outline, fill=dim(body, 0.4))
        d.polygon(front, fill=dim(face, 0.35))
        _hatch(img, outline, dim(AMBER_FACE if lit else HATCH_GRAY, 0.72), 9 * SS, 3)
        edge, text = dim(edge), dim(NUMBER_GOLD if lit else text, 0.85)
    else:
        if glow:
            d.polygon(_shape(OUTLINE, cx, cy, r * (1.0 + 0.16 * glow), angle), fill=_mix(BG, glow_color, 0.45 * glow))
        d.polygon(outline, fill=body)
        d.polygon(front, fill=face)
    w = 2 * SS
    d.line(outline + [outline[0]], fill=edge, width=w, joint="curve")
    for a, b in ((front[1], outline[1]), (front[3], outline[5]), (front[2], outline[3])):
        d.line([a, b], fill=edge, width=w)
    d.line(front + [front[0]], fill=edge, width=w, joint="curve")
    d.text((cx, cy - r * 0.12), str(value), font=_font(int(r * 0.68)), fill=text, anchor="mm",
           stroke_width=stroke, stroke_fill=stroke_color)


def _plan(base: list[list[int]], momentum: list[list[int]], animate: str, rng: random.Random,
          waves: bool = False, cascade: str | None = None, chain_groups: list[int] | None = None,
          rows: list[int] | None = None) -> list[_Die]:
    """Work out when each die starts and lands.

    By default each explosion follows right after its own die lands. With waves, every die lands first, then
    all the first explosions burst together, then all the second ones, and so on.
    """
    dice: list[_Die] = []
    stagger = 2 if len(base) <= 8 else max(1, 16 // len(base))

    def add(chains, first_settle, is_momentum, still):
        start_at = len(dice)
        grid: dict[tuple[int, int], _Die] = {}
        for ci, chain in enumerate(chains):
            for k, value in enumerate(chain):
                die = _Die(value, is_momentum, k > 0, k < len(chain) - 1, start=-100, settle=-100,
                           spin=rng.choice((-1, 1)) * rng.uniform(2.5, 4.0))
                die.chain = (is_momentum, ci)
                if chain_groups and not is_momentum:
                    die.group = chain_groups[ci]
                grid[ci, k] = die
                if rows:
                    die.row = rows[len(dice)]
                dice.append(die)
        if still:
            return 0
        for ci, chain in enumerate(chains):
            grid[ci, 0].start, grid[ci, 0].settle = 0, first_settle + ci * stagger
        if waves:
            last = max(grid[ci, 0].settle for ci in range(len(chains))) if chains else first_settle
            depth = max((len(c) for c in chains), default=0)
            # Each wave runs in three steps that never overlap: the dice burst while nothing moves, then the
            # dice slide apart to open gaps, then the bonus dice drop into the gaps one after another.
            order = [grid[ci, k] for ci, chain in enumerate(chains) for k in range(len(chain))]
            counted = {id(grid[ci, 0]) for ci in range(len(chains))}

            def rows_by_die():
                return {id(die): die.row for die in order if id(die) in counted}

            for k in range(1, depth):
                wave = [ci for ci, chain in enumerate(chains) if len(chain) > k]
                burst = last + 6
                # After the burst, every die that has to make room moves once, straight to its final spot,
                # one after another. Then the bonus dice drop into the gaps.
                before = rows_by_die()
                new = {id(grid[ci, k]) for ci in wave}
                counted.update(new)
                after = rows_by_die()
                # Every die in a row that gains or loses a die moves, since the row recenters.
                changed_rows = {after[d] for d in new} | {before[d] for d in before if before[d] != after[d]} | \
                               {after[d] for d in before if before[d] != after[d]}
                moving = sum(1 for d in before if before[d] in changed_rows or after[d] in changed_rows)
                move = burst + 9
                spread = (max(moving, 1) - 1) * CASCADE if cascade else 0
                for j, ci in enumerate(wave):
                    die = grid[ci, k]
                    grid[ci, k - 1].burst = burst
                    die.wrap, die.room, die.room_len = move, move - 1, 1  # rows and gaps change on one frame
                    die.start = move + GLIDE + spread + 3 + j * 2
                    die.settle = die.start + 9
                last = max(grid[ci, k].settle for ci in wave)
        else:
            for ci, chain in enumerate(chains):
                for k in range(1, len(chain)):
                    parent = grid[ci, k - 1]
                    die = grid[ci, k]
                    die.start = die.room = die.wrap = parent.settle
                    die.settle = die.start + 8
                    parent.burst = parent.settle
        return max((d.settle for d in dice[start_at:]), default=first_settle)

    end = add(base, 8, False, still=animate != "all")
    if animate != "all":
        end = 0
    m_first = (end + 4) if animate == "all" else 8
    add(momentum, m_first, True, still=animate == "none")
    return dice


LABEL_W = 190  # the name column in an initiative picture
GROUP_GAP = 22  # extra space between one person's rows and the next, with a faint line in it


def render_initiative(entries: list[tuple[str, list[list[int]], int]], seed: int | None = None) -> tuple[bytes, str]:
    """Draw everyone's initiative in one picture: a row each, then the rows glide into tick order.

    entries are (name, dice chains, target number), in the order the bot rolled them.
    """
    base, groups, labels, targets, ticks, pools = [], [], [], [], [], []
    for g, (name, chains, target) in enumerate(entries):
        base += chains
        groups += [g] * len(chains)
        labels.append(name)
        targets.append(target)
        ticks.append(sum(1 for chain in chains for v in chain if v >= target))
        pools.append(len(chains))
    return render(base, seed=seed, chain_groups=groups, labels=labels, targets=targets, ticks=ticks, pools=pools)


def render(base: list[list[int]], momentum: list[list[int]] | None = None, *, target: int = 8,
           momentum_state: str | None = None, animate: str = "all", seed: int | None = None,
           waves: bool = True, cascade: str | None = "up", marks: bool = True,
           chain_groups: list[int] | None = None, labels: list[str] | None = None, targets: list[int] | None = None,
           ticks: list[int] | None = None, pools: list[int] | None = None,
           per_row: int = PER_ROW) -> tuple[bytes, str]:
    """Draw a roll. Returns (file bytes, file name).

    base and momentum are dice chains as rolled, where every die after the first in a chain is a bonus die
    from an explosion. animate is "all", "momentum" (only Momentum dice tumble), or "none" (a still image).
    momentum_state is None, "pending", "passed", or "rejected". Rejected Momentum dice are
    crosshatched and dimmed, with their results still showing. The caption doesn't change between pending and passed, so a vote passing never needs a new image.
    """
    momentum = momentum or []
    rng = random.Random(seed)
    # Rows are worked out once, from the final dice. Each person's dice start their own rows.
    sizes_by_group: dict[int, list[int]] = {}
    for ci, chain in enumerate(base):
        sizes_by_group.setdefault(chain_groups[ci] if chain_groups else 0, []).append(len(chain))
    if momentum:
        sizes_by_group.setdefault(0, []).extend(len(c) for c in momentum)
    die_rows, offset = [], 0
    group_rows: dict[int, list[int]] = {}
    for g in sorted(sizes_by_group):
        rows_here = [offset + r for r in _rows_for(sizes_by_group[g], per_row)]
        group_rows[g] = rows_here
        offset = (max(rows_here) + 1) if rows_here else offset
    # The dice are made base chains first, in order, then Momentum chains. Base chains of each group are
    # contiguous, so their rows line up in that same order.
    for g in sorted(group_rows):
        n_base = sum(len(chain) for ci, chain in enumerate(base) if (chain_groups[ci] if chain_groups else 0) == g)
        die_rows += group_rows[g][:n_base]
    if momentum:
        n_base0 = sum(len(chain) for ci, chain in enumerate(base) if (chain_groups[ci] if chain_groups else 0) == 0)
        die_rows += group_rows[0][n_base0:]

    dice = _plan(base, momentum, animate, rng, waves, cascade, chain_groups, die_rows)
    rejected = momentum_state == "rejected"
    initiative = labels is not None
    final_rows = [die.row for die in dice]
    single_row = not initiative and max(final_rows, default=0) == 0
    rows = 1 if single_row else max(final_rows) + 1
    step = DIE + GAP
    slots = max(final_rows.count(r) for r in set(final_rows)) if final_rows else 1
    if initiative:
        w = PAD * 2 + LABEL_W + slots * DIE + (slots - 1) * GAP
    else:
        w = PAD * 2 + slots * DIE + (slots - 1) * GAP
    h = PAD * 2 + rows * DIE + (rows - 1) * GAP + CAPTION
    if initiative:
        h += (len(labels) - 1) * GROUP_GAP
    last = max([d.settle for d in dice] + [0])
    total = 0 if animate == "none" else last + 7
    # Initiative rows glide into tick order once every die has landed. Ties go to the bigger pool (p. 101).
    sort_at, remap = None, {}
    if initiative:
        order = sorted(range(len(labels)), key=lambda g: (-ticks[g], -pools[g], g))
        group_rows = {g: sorted({final_rows[i] for i, die in enumerate(dice) if die.group == g})
                      for g in range(len(labels))}
        nxt = 0
        for g in order:
            for row in group_rows[g]:
                remap[row] = nxt
                nxt += 1
        if any(k != v for k, v in remap.items()) and animate != "none":
            sort_at = last + 8
            total = sort_at + GLIDE + 8
        elif animate == "none":
            sort_at = 0
    r = DIE * 0.5 * SS
    caption_font = _font(20 * SS)  # readable when Discord shrinks the image on a phone

    def aim(die):
        return targets[die.group] if targets else target

    def counted(f):
        base_hits = sum(1 for d in dice if not d.momentum and f >= d.settle and d.value >= aim(d))
        mom_hits = sum(1 for d in dice if d.momentum and f >= d.settle and d.value >= aim(d))
        return base_hits, mom_hits

    last_pos: list[tuple[float, float] | None] = [None] * len(dice)
    last_row: list[int | None] = [None] * len(dice)
    last_target: list[tuple[float, float] | None] = [None] * len(dice)
    last_present: list[float] | None = None
    glides: dict[int, tuple[tuple[float, float], int]] = {}
    lifted: set[int] = set()  # dice changing rows, drawn on top
    frames = []
    for f in range(total + 1):
        img = Image.new("RGB", (w * SS, h * SS), BG)
        d = ImageDraw.Draw(img)
        for gx in range(0, w * SS, 22 * SS):
            d.line([(gx, 0), (gx, h * SS)], fill=GRID, width=1)
        for gy in range(0, h * SS, 22 * SS):
            d.line([(0, gy), (w * SS, gy)], fill=GRID, width=1)

        # Where each die sits. Bonus dice push the dice after them over as they arrive.
        present = [1.0 if not die.bonus else _ease(min(1.0, max(0.0, (f - die.room) / die.room_len)))
                   for die in dice]
        if f >= total:
            present = [1.0] * len(dice)
        # Every row is centered, so dice spread out from the middle as bonus dice arrive.
        # Each die keeps the row worked out at the start, so dice only slide along their own row. A bonus die
        # still arriving takes its place right away, and the row widens as it slides in.
        rows_of: dict[int, list[int]] = {}
        packed = final_rows
        for i, row in enumerate(packed):
            rows_of.setdefault(row, []).append(i)
        positions = [(0.0, 0.0)] * len(dice)
        row_of = [0] * len(dice)
        sorted_now = sort_at is not None and f >= sort_at
        shown = {row: (remap.get(row, row) if sorted_now else row) for row in rows_of}
        # Each person's rows sit a little apart from the next person's.
        rank, prev = {}, None
        for row in sorted(rows_of, key=lambda r: shown[r]):
            group = dice[rows_of[row][0]].group
            rank[row] = (rank[prev] + (group != dice[rows_of[prev][0]].group)) if prev is not None else 0
            prev = row
        for row, members in rows_of.items():
            visible = sum(present[i] for i in members)
            if initiative:
                left = PAD + LABEL_W  # rows line up after the names
            else:
                left = (w - (visible * DIE + max(0.0, visible - 1) * GAP)) / 2
            y = PAD + DIE / 2 + shown[row] * step + (rank[row] * GROUP_GAP if initiative else 0)
            x = 0.0
            for i in members:
                positions[i] = (left + x + DIE / 2 * present[i], y)
                row_of[i] = shown[row]
                x += present[i] * step
        # A die that changes rows glides there from where it was, instead of jumping. So does a die whose row
        # recenters because another die left it or joined it.
        steady = last_present is not None and present == last_present
        starting: list[int] = []
        for i in range(len(dice)):
            moved_row = last_row[i] is not None and row_of[i] != last_row[i]
            jumped = (waves or steady) and last_target[i] is not None and i not in glides and (
                abs(positions[i][0] - last_target[i][0]) > 0.5 or abs(positions[i][1] - last_target[i][1]) > 0.5)
            if (moved_row or jumped) and last_pos[i] is not None and i not in glides:
                starting.append(i)
                if moved_row:
                    lifted.add(i)
            last_target[i] = positions[i]
        # Dice that start moving together go one after another, in reading order or its reverse.
        if cascade == "down":
            starting.sort(key=lambda i: (last_pos[i][1], last_pos[i][0]))
        elif cascade == "up":
            starting = _clear_path_order(starting, last_pos, positions)
        together = sort_at is not None and f == sort_at  # sorted rows move as whole rows, all at once
        for n, i in enumerate(starting):
            glides[i] = (last_pos[i], f + (n * CASCADE if cascade and not together else 0))
        for i in range(len(dice)):
            if i in glides:
                (fx, fy), began = glides[i]
                t = (f - began) / GLIDE
                if t >= 1 or f >= total:
                    del glides[i]
                    lifted.discard(i)
                else:
                    e = _ease(max(0.0, t))
                    tx, ty = positions[i]
                    positions[i] = (fx + (tx - fx) * e, fy + (ty - fy) * e)
            last_row[i] = row_of[i]
            last_pos[i] = positions[i]
        last_present = present

        # Under each die that exploded and the bonus dice it set off, a bracket joins them as one chain.
        # A chain that wraps onto the next row gets a piece of bracket on each row.
        if marks:
            chains_all: dict[tuple, list[int]] = {}
            for i, die in enumerate(dice):
                chains_all.setdefault(die.chain, []).append(i)
            for members in chains_all.values():
                if len(members) < 2:
                    continue
                # The bracket waits until the chain's last bonus die lands, then draws in left to right.
                done = max(dice[i].settle for i in members)
                grow = 1.0 if f >= total else _ease(min(1.0, max(0.0, (f - done) / 5)))
                if f < done and f < total:
                    continue
                by_row: dict[float, list[float]] = {}
                for i in members:
                    by_row.setdefault(round(positions[i][1]), []).append(positions[i][0])
                # A chain too long for one row gets a bracket piece per row. Where it breaks, the piece
                # ends in an arrow instead of a closed end, and the next row's piece starts with one, like a
                # line of text carrying on.
                ys = sorted(by_row)
                gone = rejected and dice[members[0]].momentum
                color = _mix(BG, BURST, 0.75 * (REJECTED if gone else 1.0))
                for n, y in enumerate(ys):
                    xs = by_row[y]
                    x0, x1 = (min(xs) - DIE * 0.42) * SS, (max(xs) + DIE * 0.42) * SS
                    x1 = x0 + (x1 - x0) * max(grow, 0.02)
                    yb = (y + DIE * 0.56) * SS
                    first, last = n == 0, n == len(ys) - 1
                    tick = 6 * SS
                    points = ([(x0, yb - tick)] if first else []) + [(x0, yb), (x1, yb)] + \
                             ([(x1, yb - tick)] if last else [])
                    d.line(points, fill=color, width=3 * SS, joint="curve")
                    head = 7 * SS
                    if not last and grow >= 1:  # carries on below
                        d.polygon([(x1 + head, yb), (x1 - 2, yb - head), (x1 - 2, yb + head)], fill=color)
                    if not first:  # carried on from above
                        d.polygon([(x0 + head * 1.6, yb), (x0 + 2, yb - head), (x0 + 2, yb + head)], fill=color)

        # Dice moving to a new row are drawn last, a little bigger, as if picked up and set down on top.
        lift = {i: math.sin(min(1.0, max(0.0, (f - began) / GLIDE)) * math.pi)
                for i, (_, began) in glides.items() if i in lifted}
        order = [i for i in range(len(dice)) if i not in lift] + list(lift)
        for i in order:
            die = dice[i]
            if f < die.start and f < total:
                continue
            cx, cy = positions[i][0] * SS, positions[i][1] * SS
            if die.bonus and f < total:
                cy -= (1 - _ease(min(1.0, max(0.0, (f - die.start) / 6)))) * DIE * 1.2 * SS
            if f < die.settle and f < total:
                p = (f - die.start) / max(1, die.settle - die.start)
                angle = die.spin * (1 - _ease(p)) * math.pi
                wobble = 1.0 + 0.06 * math.sin(p * math.pi * 5)
                bounce = -abs(math.sin(p * math.pi * 3)) * (1 - p) * DIE * 0.4 * SS
                _draw_die(img, cx, cy + bounce, r * wobble, rng.randint(1, 10), momentum=die.momentum, state="rolling",
                          angle=angle)
                continue
            gone = die.momentum and rejected
            keep = REJECTED if gone else 1.0  # a rejected die's burst dims with it
            if die.value >= aim(die):
                state = "success"
            elif die.value == 1:
                state = "one"
            else:
                state = "fail"
            since = f - die.settle
            pop = 1.0 + 0.12 * max(0.0, 1 - since / 3)
            glow = (1.0 if since > 2 else since / 2) if state == "success" and not gone else 0.0
            boom = f - die.burst
            if die.explodes and 0 <= boom <= 6:
                b = min(1.0, boom / 3)
                # The burst flares, then settles to a faint mark that stays, so an exploded die stays marked.
                settle = 0.0 if boom < 4 else (boom - 4) / 3
                size = 1.0 + 0.9 * b - 0.55 * settle
                fade = 1.0 - (1.0 - LINGER) * settle
                _burst(d, cx, cy, r * size, points=12, inner=0.55, angle=boom * 0.15, fade=fade * keep)
                pop = 1.0 + 0.18 * math.sin(min(boom, 6) / 6 * math.pi)
            elif die.explodes and boom > 6 and marks:
                _burst(d, cx, cy, r * 1.35, points=12, inner=0.55, angle=6 * 0.15, fade=LINGER * keep)
            _draw_die(img, cx, cy, r * pop * (1 + 0.12 * lift.get(i, 0.0)), die.value, momentum=die.momentum,
                      state=state, glow=glow, rejected=gone)
        for i, die in enumerate(dice):
            if die.bonus and (f >= die.settle or f >= total):
                _burst(d, positions[i][0] * SS - r * 0.78, positions[i][1] * SS - r * 0.78, 13 * SS, points=8,
                       fade=REJECTED if die.momentum and rejected else 1.0)

        if initiative:
            # A faint line between people, hidden while the rows trade places.
            moving_rows = sort_at is not None and sort_at <= f < sort_at + GLIDE + 2 and f < total
            if not moving_rows:
                spans = {}
                for i, die in enumerate(dice):
                    lo, hi = spans.get(die.group, (1e9, -1e9))
                    spans[die.group] = (min(lo, positions[i][1]), max(hi, positions[i][1]))
                ordered = sorted(spans.values())
                for (_, hi), (lo, _) in zip(ordered, ordered[1:]):
                    y = (hi + lo) / 2 * SS
                    d.line([(PAD * SS, y), ((w - PAD) * SS, y)], fill=_mix(BG, MUTED, 0.3), width=2 * SS)
            name_font, tick_font = _font(19 * SS), _font(30 * SS)
            for g, name in enumerate(labels):
                mine = [i for i, die in enumerate(dice) if die.group == g]
                if not mine:
                    continue
                top = min(positions[i][1] for i in mine)
                y = sum(positions[i][1] for i in mine if abs(positions[i][1] - top) < step / 2) / \
                    sum(1 for i in mine if abs(positions[i][1] - top) < step / 2)
                short = name if len(name) <= 13 else name[:12] + "…"
                d.text(((PAD + 4) * SS, y * SS), short, font=name_font, fill=WHITE, anchor="lm")
                done = max(dice[i].settle for i in mine)
                tick_text, tick_color = (str(ticks[g]), TEAL_GLOW) if f >= done or f >= total else ("…", MUTED)
                d.text(((PAD + LABEL_W - 22) * SS, y * SS), tick_text, font=tick_font, fill=tick_color, anchor="rm")
            caption = "Initiative order" if sort_at is None or f >= sort_at else "Initiative"
            color = WHITE if f >= total else MUTED
            d.text((w * SS / 2, (h - CAPTION / 2 - 4) * SS), caption, font=caption_font, fill=color, anchor="mm")
            frames.append(img.reduce(SS))
            continue

        b_hits, m_hits = counted(f if f < total else 10**6)
        if f < min(dd.settle for dd in dice) and f < total:
            caption, color = "rolling…", MUTED
        else:
            caption = f"{b_hits} success{'es' if b_hits != 1 else ''}"
            if momentum and not rejected:
                caption += f" + {m_hits} from Momentum"
            elif momentum and rejected:
                caption += ". Momentum rejected"
            color = WHITE if f >= total else MUTED
        d.text((w * SS / 2, (h - CAPTION / 2 - 4) * SS), caption, font=caption_font, fill=color, anchor="mm")
        frames.append(img.reduce(SS))

    if animate == "none":
        out = io.BytesIO()
        frames[-1].save(out, format="PNG", optimize=True)
        return out.getvalue(), "roll.png"

    # One palette for every frame, built from a few representative ones, so colors don't flicker.
    picks = sorted({0, len(frames) // 3, len(frames) // 2, (2 * len(frames)) // 3, len(frames) - 1})
    sample = Image.new("RGB", (frames[0].width, frames[0].height * len(picks)))
    for k, idx in enumerate(picks):
        sample.paste(frames[idx], (0, frames[0].height * k))
    palette = sample.quantize(colors=200, method=Image.Quantize.MEDIANCUT)
    paletted = [fr.quantize(palette=palette, dither=Image.Dither.NONE) for fr in frames]
    durations = [FRAME_MS] * (len(paletted) - 1) + [HOLD_FRAME_MS]
    # Identical frames get merged into one long frame, so each pause frame flips the corner pixel, which
    # Discord's rounded corners hide.
    still = paletted[-1]
    corner = still.getpixel((0, 0))
    other = still.getpixel((PAD // 2, PAD // 2))
    if other == corner:
        other = (corner + 1) % 256
    flipped = still.copy()
    flipped.putpixel((0, 0), other)
    for k in range(HOLD_FRAMES):
        paletted.append(flipped if k % 2 == 0 else still)
        durations.append(HOLD_FRAME_MS)
    out = io.BytesIO()
    paletted[0].save(out, format="GIF", save_all=True, append_images=paletted[1:], duration=durations, loop=0,
                     optimize=False, disposal=1, palette=bytes(paletted[0].getpalette()))
    return out.getvalue(), "roll.gif"
