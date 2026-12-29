"""Make the pictures in the README and docs from the bot's real output.

Each picture runs example rolls and panels through the same code the bot uses, then lays the result out in a
Discord-style chat and saves it to docs/images. Run it again after changing how a post looks:

    python tools/docs_images.py

Needs Playwright and a Chromium or Chrome browser (set CHROME to its path if it isn't found).
"""
from __future__ import annotations

import asyncio
import html
import io
import os
import re
import sys
from pathlib import Path
from types import SimpleNamespace

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

from storypath_roller import animation as A, dice, home, panels, render  # noqa: E402
from storypath_roller.db import Character, Resources  # noqa: E402
from storypath_roller.ui import PanelState, RollPanel, SGRollButton, VoteButton, roll_view  # noqa: E402

OUT = ROOT / "docs" / "images"
SCALE = 2
WIDTH = 560  # chat column width, in CSS pixels
DICE_BOX = 400  # how wide Discord shows the dice picture
LOOP_PAUSE_MS = 3500  # docs GIFs rest on the result this long, then replay
NAMES = {1: "Alex", 2: "Sam", 3: "Jordan", 9: "Storyguide"}
BOT = "Storypath Roller"

CSS = """
* { box-sizing: border-box; }
body { margin: 0; background: #313338; font-family: Inter, 'Noto Sans', sans-serif; color: #dbdee1; }
.wrap { width: %dpx; padding: 2px 16px; background: #313338; }
.msg { display: flex; gap: 14px; padding: 12px 0; }
.msg.eph { background: rgba(88,101,242,0.08); margin: 0 -16px; padding: 12px 16px; }
pre.code { background: #2b2d31; border: 1px solid #1e1f22; border-radius: 4px; padding: 8px 10px; margin: 4px 0;
           font: 13px/1.45 'DejaVu Sans Mono', monospace; white-space: pre-wrap; color: #dbdee1; }
code { background: #2b2d31; border-radius: 3px; padding: 1px 4px; font: 13px 'DejaVu Sans Mono', monospace; }
.link { color: #00a8fc; }
.av { width: 40px; height: 40px; border-radius: 50%%; flex: none; background: #101828 center/cover; }
.body { flex: 1; min-width: 0; }
.who { color: #f2f3f5; font-weight: 600; font-size: 15px; }
.tag { background: #5865f2; color: #fff; font-size: 10px; font-weight: 600; padding: 1px 4px; border-radius: 3px;
       margin-left: 5px; vertical-align: 2px; }
.time { color: #949ba4; font-size: 12px; margin-left: 6px; }
.text { font-size: 15px; line-height: 1.4; margin-top: 2px; }
.h1 { font-size: 22px; font-weight: 700; color: #f2f3f5; margin: 6px 0 4px; line-height: 1.25; }
.h2 { font-size: 19px; font-weight: 700; color: #f2f3f5; margin: 6px 0 4px; line-height: 1.25; }
.sub { font-size: 12px; color: #949ba4; }
b { color: #f2f3f5; font-weight: 600; }
.mention { background: rgba(88,101,242,0.3); color: #c9cdfb; border-radius: 3px; padding: 0 2px; font-weight: 500; }
.embed { background: #2b2d31; border-left: 4px solid #23a55a; border-radius: 4px; padding: 8px 14px 12px 12px;
         margin-top: 6px; max-width: 480px; font-size: 14px; line-height: 1.4; }
.etitle { color: #f2f3f5; font-weight: 600; font-size: 15px; margin: 2px 0 6px; }
.fname { color: #f2f3f5; font-weight: 600; font-size: 14px; margin: 8px 0 1px; }
.foot { color: #b5bac1; font-size: 12px; margin-top: 8px; }
.row { display: flex; gap: 8px; margin-top: 8px; flex-wrap: wrap; }
.btn { font-size: 14px; font-weight: 500; color: #fff; border-radius: 4px; padding: 0 14px; height: 32px;
       display: flex; align-items: center; background: #4e5058; }
.btn.primary { background: #5865f2; } .btn.success { background: #248046; } .btn.danger { background: #da373c; }
.btn.off { opacity: 0.5; }
.select { width: 100%%; max-width: 480px; height: 40px; background: #1e1f22; border-radius: 4px; display: flex;
          align-items: center; justify-content: space-between; padding: 0 12px; font-size: 14px; color: #dbdee1; }
.select.ph { color: #949ba4; }
.eph-note { font-size: 12px; color: #949ba4; margin-top: 6px; }
.eph-note u { color: #00a8fc; text-decoration: none; }
.dice { width: %dpx; border-radius: 8px; margin-top: 6px; background: #000; }
.file { margin-top: 6px; width: 400px; background: #2b2d31; border: 1px solid #1e1f22; border-radius: 8px;
        padding: 12px; display: flex; gap: 10px; align-items: center; }
.file .ic { width: 28px; height: 36px; background: #4e5058; border-radius: 3px; }
.file .nm { color: #00a8fc; font-size: 15px; } .file .sz { color: #949ba4; font-size: 12px; }
.grid { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.grid .embed { max-width: none; margin-top: 0; }
.label { color: #949ba4; font-size: 12px; text-transform: uppercase; letter-spacing: .03em; margin: 2px 0 4px; }
""" % (WIDTH, DICE_BOX)


# Text

def md(text: str) -> str:
    """The bits of Discord markdown the bot uses, as HTML."""
    out = []
    code: list[str] | None = None
    for line in (text or "").split("\n"):
        if line.startswith("```"):
            if code is None:
                code = []
            else:
                out.append('<pre class="code">' + html.escape("\n".join(code)) + "</pre>")
                code = None
            continue
        if code is not None:
            code.append(line)
            continue
        line = html.escape(line)
        line = re.sub(r"&lt;(https?://[^&]+)&gt;", r'<span class="link">\1</span>', line)
        line = re.sub(r"`([^`]+)`", r'<code>\1</code>', line)
        line = re.sub(r"\*\*(.+?)\*\*", r"<b>\1</b>", line)
        line = re.sub(r"(?<![*\w])\*(?!\s)(.+?)\*(?!\*)", r"<i>\1</i>", line)
        line = re.sub(r"~~(.+?)~~", r"<s>\1</s>", line)
        line = re.sub(r"&lt;@(\d+)&gt;", lambda m: f'<span class="mention">@{NAMES.get(int(m[1]), "player")}</span>', line)
        line = re.sub(r"&lt;#\d+&gt;", '<span class="mention">#session</span>', line)
        line = re.sub(r"&lt;t:\d+:R&gt;", "in 23 hours", line)
        line = re.sub(r"&lt;t:\d+:d&gt;", "12/09/2026", line)
        if line.startswith("# "):
            out.append(f'<div class="h1">{line[2:]}</div>')
        elif line.startswith("## "):
            out.append(f'<div class="h2">{line[3:]}</div>')
        elif line.startswith("-# "):
            out.append(f'<div class="sub">{line[3:]}</div>')
        else:
            out.append(f"<div>{line or '&nbsp;'}</div>")
    return "".join(out)


def embed_html(embed) -> str:
    data = embed.to_dict()
    color = data.get("color")
    style = f' style="border-left-color:#{color:06x}"' if color is not None else ""
    parts = [f'<div class="embed"{style}>']
    if data.get("title"):
        parts.append(f'<div class="etitle">{html.escape(data["title"])}</div>')
    if data.get("description"):
        parts.append(md(data["description"]))
    for f in data.get("fields", []):
        parts.append(f'<div class="fname">{html.escape(f["name"])}</div><div>{md(f["value"])}</div>')
    if data.get("footer"):
        parts.append(f'<div class="foot">{html.escape(data["footer"]["text"])}</div>')
    parts.append("</div>")
    return "".join(parts)


def view_html(view) -> str:
    if view is None:
        return ""
    rows: dict[int, list] = {}
    for n, child in enumerate(view.children):
        item = getattr(child, "item", child)
        row = item.row if item.row is not None else 0
        rows.setdefault(row, []).append(item)
    out = []
    for row in sorted(rows):
        cells = []
        for item in rows[row]:
            if hasattr(item, "placeholder") and not hasattr(item, "label"):
                picked = [o.label for o in getattr(item, "options", []) if o.default]
                text = html.escape(", ".join(picked) if picked else (item.placeholder or "Select"))
                cells.append(f'<div class="select{"" if picked else " ph"}"><span>{text}</span><span>⌄</span></div>')
            else:
                style = {1: "primary", 2: "secondary", 3: "success", 4: "danger"}.get(item.style.value, "")
                label = html.escape(((str(item.emoji) + " ") if item.emoji else "") + (item.label or ""))
                cells.append(f'<div class="btn {style}{" off" if item.disabled else ""}">{label}</div>')
        out.append(f'<div class="row">{"".join(cells)}</div>')
    return "".join(out)


def message(*, content: str = "", embeds=(), view=None, dice_box: tuple[int, int] | None = None, file: str | None = None,
            ephemeral: bool = False, author: str = BOT, bot: bool = True) -> str:
    parts = [f'<div class="msg{" eph" if ephemeral else ""}"><div class="av" style="background-image:url(avatar.png)"></div>',
             '<div class="body">', f'<span class="who">{author}</span>']
    if bot:
        parts.append('<span class="tag">APP</span>')
    parts.append('<span class="time">Today at 9:41 PM</span>')
    if content:
        parts.append(f'<div class="text">{md(content)}</div>')
    if dice_box:
        w, h = dice_box
        parts.append(f'<div id="dice" class="dice" style="height:{round(DICE_BOX * h / w)}px"></div>')
    if file:
        parts.append(f'<div class="file"><div class="ic"></div><div><div class="nm">{file}</div>'
                     f'<div class="sz">2.1 KB</div></div></div>')
    parts += [embed_html(e) for e in embeds]
    parts.append(view_html(view))
    if ephemeral:
        parts.append('<div class="eph-note">👁 Only you can see this · <u>Dismiss message</u></div>')
    parts.append("</div></div>")
    return "".join(parts)


# Example characters and rolls

def character(cid: int, name: str, owner: int | None, status: str = "active") -> Character:
    text = (ROOT / "examples" / "mara.yaml").read_text()
    if name != "Mara Okafor":
        first = name.split()[0]
        text = text.replace("Mara Okafor", name).replace("short_name: Mara", f"short_name: {first}")
    return Character(cid, 100, owner, name, status, text, 3, [], False, None)


MARA = character(1, "Mara Okafor", 1)
JUN = character(2, "Jun Reyes", 2)
KAI = character(3, "Kai Dalton", 3, "away")
BOUNCER = character(4, "Bouncer", None, "npc")
ROSTER = [MARA, JUN, KAI, BOUNCER]


def ctx(sg=False, momentum=4):
    game = SimpleNamespace(channel_id=100, vote_hours=24, animate=True, sg_log_channel_id=None)
    session = SimpleNamespace(id=1, momentum=momentum, practice=False, cast_ids=[1, 2], thread_id=200)
    return SimpleNamespace(session=session, user=SimpleNamespace(id=9 if sg else 1, display_name="Alex"), sg=sg,
                           game=game, channel=SimpleNamespace(id=200), store=None)


def roll(label, pool, base, momentum_dice=None, status=None, **spec_kw):
    spec = dice.RollSpec(label=label, pool=pool, **spec_kw)
    result = dice.RollResult(spec, base, momentum_dice or [])
    payload = {"result": result.to_dict(), "momentum_status": status}
    return payload


def card(actor, payload, footer="Momentum 4/12", view=None):
    plain, embed = render.roll_message(actor, payload, practice=False, momentum_footer=footer)
    return plain, embed


def loop_gif(data: bytes) -> list[tuple[Image.Image, int]]:
    """The animation's frames, without the ten-minute rest, ending on a shorter pause so the docs replay it."""
    im = Image.open(io.BytesIO(data))
    frames = []
    for k in range(im.n_frames - A.HOLD_FRAMES):
        im.seek(k)
        frames.append((im.convert("RGB"), im.info.get("duration", A.FRAME_MS)))
    if frames:
        frames[-1] = (frames[-1][0], LOOP_PAUSE_MS)
    return frames


def save_gif(path: Path, frames: list[tuple[Image.Image, int]]) -> None:
    images = [f for f, _ in frames]
    picks = sorted({0, len(images) // 2, len(images) - 1})
    sample = Image.new("RGB", (images[0].width, images[0].height * len(picks)))
    for n, k in enumerate(picks):
        sample.paste(images[k], (0, images[0].height * n))
    palette = sample.quantize(colors=240, method=Image.Quantize.MEDIANCUT)
    paletted = [f.quantize(palette=palette, dither=Image.Dither.NONE) for f in images]
    paletted[0].save(path, save_all=True, append_images=paletted[1:], duration=[d for _, d in frames], loop=0,
                     optimize=False, disposal=1, palette=bytes(paletted[0].getpalette()))


def avatar(path: Path) -> None:
    size = 160
    img = Image.new("RGB", (size, size), A.BG)
    A._draw_die(img, size / 2, size / 2 + 4, size * 0.36, 10, momentum=False, state="success", glow=1.0)
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).ellipse([0, 0, size - 1, size - 1], fill=255)
    out = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    out.paste(img, (0, 0), mask)
    out.save(path)


# The pictures

async def pictures():
    """(file name, HTML body, dice animation bytes or None)."""
    shots = []

    # A roll as it lands, animated
    first = roll("Manipulation + Persuasion", 6, [[10, 7], [9], [7], [5], [3], [1]], enhancement=2,
                 enhancement_notes=["Skilled Liar +2"], difficulty=3, note="Bluffing past the bouncer")
    gif, _ = A.render([[10, 7], [9], [7], [5], [3], [1]], seed=4)
    plain, embed = card("Mara", first)
    size = Image.open(io.BytesIO(gif)).size
    shots.append(("roll-post.gif", message(content=plain, dice_box=size, embeds=[embed],
                                           view=roll_view(1, vote_id=None, can_spend=True, can_reroll=True)), gif))

    # Character panel, and the screen before there's a character
    res = Resources(1, 2, ["bruised"], False)
    panel = home.CharacterPanel(ctx(), [MARA], MARA, res)
    shots.append(("character-panel.png", message(embeds=[panel.embed()], view=panel, ephemeral=True), None))
    empty = home.CharacterPanel(ctx(), [], None, None)
    shots.append(("character-new.png", message(embeds=[empty.embed()], view=empty, ephemeral=True), None))

    # Roll panel
    rp = RollPanel(ctx(), MARA, Resources(1, 3, [], False),
                   PanelState(char_id=1, attribute="manipulation", skill="persuasion", bonuses=["Skilled Liar"], note="Bluffing past the bouncer"))
    shots.append(("roll-panel.png", message(embeds=[rp.embed()], view=rp, ephemeral=True), None))

    # A roll result on its own
    _, embed = card("Mara", first)
    shots.append(("roll-result.png", message(embeds=[embed], view=roll_view(1, vote_id=None, can_spend=True,
                                                                             can_reroll=True)), None))

    # A roll with a Momentum vote open, and a Momentum vote post
    pending = roll("Presence + Persuasion", 4, [[9], [5], [3], [8]], [[9], [10, 8]], "pending", difficulty=3,
                   momentum=2)
    _, pend_embed = card("Mara", pending, "Momentum 2/12")
    vote = SimpleNamespace(amount=1, reason="Jun's Skill Trick Fast Talk", requester_id=2, voters=[1, 3],
                           ballots={"1": True}, deadline=1_900_000_000, missing=lambda: [3])
    vview = SimpleNamespace(children=[VoteButton(1, "y"), VoteButton(1, "n")])
    shots.append(("momentum-vote.png",
                  message(embeds=[pend_embed], view=roll_view(2, vote_id=1, can_spend=False, can_reroll=True))
                  + message(content=render.vote_text(vote), view=vview), None))

    # SG panel and Players screen
    sgp = home.SGPanel(ctx(sg=True), SimpleNamespace(mention="#the-campaign"), True, None)
    sgp.roster = ROSTER
    sgp.summary = ["**Session**: Canon session", "**Momentum**: 4 of 12", "**Players**: Mara, Jun",
                   "**Away**: Kai", "**Waiting**: 1 Momentum vote"]
    sgp.rebuild()
    shots.append(("sg-panel.png", message(embeds=[sgp.embed()], view=sgp, ephemeral=True), None))
    sgp.screen = "players"
    sgp.rebuild()
    shots.append(("sg-players.png", message(embeds=[sgp.embed()], view=sgp, ephemeral=True), None))

    # Request panel, and the request it posts
    rq = panels.RequestPanel(ctx(sg=True), [MARA, JUN, BOUNCER])
    rq.state.attribute, rq.state.skill, rq.state.difficulty = "manipulation", "persuasion", 2
    rq.state.note = "Getting past the doorman"
    rq.rebuild()
    posted = {}

    async def create_request(**kw):
        posted.setdefault("n", 0)
        posted["n"] += 1
        return posted["n"]

    async def send(text, view):
        posted["text"], posted["view"] = text, view

    req_ctx = ctx(sg=True)
    req_ctx.store = SimpleNamespace(create_request=create_request)
    await (panels.post_request(req_ctx, SimpleNamespace(id=200), [(MARA, "Manipulation + Persuasion"),
                                                                       (JUN, "Manipulation + Persuasion")],
                                    difficulty=2, complication=1, hidden=False, note="Getting past the doorman",
                                    opposed=None, send=send))
    shots.append(("request.png", message(embeds=[rq.embed()], view=rq, ephemeral=True)
                  + message(content=posted["text"], view=posted["view"]), None))

    # Hidden Difficulty roll, and what the SG button shows
    hidden = roll("Intellect + Investigation", 5, [[9], [8], [4], [2], [10, 3]], difficulty=4, difficulty_hidden=True,
                  enhancement=1, enhancement_notes=["Forensics +1"])
    _, hid_embed = card("Jun", hidden)
    hview = SimpleNamespace(children=[SGRollButton(3)])
    shots.append(("sg-view.png", message(embeds=[hid_embed], view=hview)
                  + message(content="**Jun**\n" + render.sg_details(hidden), ephemeral=True), None))

    # Initiative
    entries = [("Mara", [[3], [9], [1], [10, 8], [6]], 8), ("Jun", [[2], [5], [7], [4]], 8),
               ("Bouncer", [[9], [8], [10, 3], [2], [5], [6]], 8), ("Thug", [[4], [8], [1], [3], [5]], 8)]
    igif, _ = A.render_initiative(entries, seed=2)
    order = sorted(entries, key=lambda e: (-sum(1 for c in e[1] for v in c if v >= 8), -len(e[1])))
    text = "\n".join(["## Initiative"] + [f"**{sum(1 for c in e[1] for v in c if v >= 8)}** · {e[0]}" for e in order]
                     + ["-# Ties go to the bigger pool."])
    shots.append(("initiative.gif", message(content=text, dice_box=Image.open(io.BytesIO(igif)).size), igif))

    # Session start
    start = "\n".join(["## 🎬 Session started", "• Momentum: 2", "• Cast: Mara, Jun", "• Inspiration refilled"])
    shots.append(("session-start.png", message(content=start), None))

    # The template message
    text, _ = home.template_message()
    shots.append(("get-template.png", message(content=text, file="character-template.yaml", ephemeral=True), None))

    # A gallery of results
    cases = [
        ("Success", roll("Dexterity + Athletics", 5, [[9], [8], [6], [3], [10, 2]], difficulty=2)),
        ("Failure", roll("Cunning + Larceny", 4, [[7], [5], [9], [2]], difficulty=2)),
        ("Botch", {**roll("Might + Athletics", 3, [[1], [3], [5]], difficulty=2), "consolation": 2}),
        ("Hidden Difficulty", roll("Intellect + Investigation", 4, [[9], [4], [8], [2]], difficulty=3,
                                   difficulty_hidden=True)),
    ]
    cells = "".join(f'<div><div class="label">{name}</div>{embed_html(card("Mara", p, None)[1])}</div>'
                    for name, p in cases)
    shots.append(("results.png", f'<div class="grid">{cells}</div>', None))
    return shots


def dice_examples():
    """Bare dice animations, as the bot draws them, looping for the docs."""
    return [
        ("dice-roll.gif", A.render([[9], [3], [8], [1], [6], [7]], seed=1)[0]),
        ("dice-explosions.gif", A.render([[10, 10, 4], [9], [3], [10, 8], [1], [6], [5], [9]], seed=3)[0]),
        ("dice-momentum.gif", A.render([[9], [5], [3], [8]], [[10, 2], [8]], momentum_state="pending", seed=5)[0]),
        ("dice-rejected.png", A.render([[9], [5], [3], [8]], [[10, 2], [8]], momentum_state="rejected",
                                       animate="none")[0]),
    ]


async def shoot():
    from playwright.async_api import async_playwright

    OUT.mkdir(parents=True, exist_ok=True)
    avatar(OUT / "avatar.png")
    chrome = os.environ.get("CHROME") or next((p for p in ("/usr/bin/google-chrome", "/usr/bin/chromium",
                                                          "/usr/bin/chromium-browser") if os.path.exists(p)), None)
    async with async_playwright() as p:
        browser = await p.chromium.launch(executable_path=chrome) if chrome else await p.chromium.launch()
        page = await browser.new_page(device_scale_factor=SCALE, viewport={"width": WIDTH + 40, "height": 800})
        for name, body, gif in await pictures():
            doc = f'<html><head><base href="file://{OUT}/"><style>{CSS}</style></head><body><div class="wrap">{body}</div></body></html>'
            tmp = OUT / "_page.html"
            tmp.write_text(doc)
            await page.goto(tmp.as_uri())
            await page.wait_for_load_state("networkidle")
            shot = Image.open(io.BytesIO(await (await page.query_selector(".wrap")).screenshot())).convert("RGB")
            if gif is None:
                shot.save(OUT / name, optimize=True)
                print("wrote", name)
                continue
            # Put each animation frame where the dice picture goes in the post.
            box = await page.eval_on_selector("#dice", "e => { const r = e.getBoundingClientRect(); "
                                                       "const w = document.querySelector('.wrap').getBoundingClientRect();"
                                                       " return [r.left - w.left, r.top - w.top, r.width, r.height] }")
            x, y, w, h = (round(v * SCALE) for v in box)
            frames = []
            source = loop_gif(gif)
            # Every other frame, each shown twice as long, keeps these big pictures to a sensible size.
            for k in range(0, len(source), 2):
                frame = source[min(k + 1, len(source) - 1)][0] if k + 1 < len(source) else source[k][0]
                ms = sum(m for _, m in source[k:k + 2])
                img = shot.copy()
                img.paste(frame.resize((w, h), Image.LANCZOS), (x, y))
                frames.append((img, ms))
            save_gif(OUT / name, frames)
            print("wrote", name)
        (OUT / "_page.html").unlink(missing_ok=True)
        await browser.close()
    for name, data in dice_examples():
        if name.endswith(".gif"):
            save_gif(OUT / name, loop_gif(data))
        else:
            (OUT / name).write_bytes(data)
        print("wrote", name)
    (OUT / "avatar.png").unlink(missing_ok=True)


if __name__ == "__main__":
    asyncio.run(shoot())
