"""Save frames the Python version draws, with the tumbling it used, for the Rust tests to draw again.

Run from the repository root: python rust/parity/make_frames.py
"""

import json
import random
import shutil
import sys
from pathlib import Path

sys.path.insert(0, ".")
from PIL import Image  # noqa: E402

from storypath_roller import animation as A  # noqa: E402

OUT = Path("rust/target/parity/frames")


class Done(Exception):
    """The frames are drawn. Writing the GIF isn't needed."""


class Tumbling(random.Random):
    """Remembers how dice spun and which faces flashed by."""

    spins, faces, side = [], [], 1

    def choice(self, options):
        type(self).side = super().choice(options)
        return self.side

    def uniform(self, a, b):
        turns = super().uniform(a, b)
        self.spins.append(self.side * turns)
        return turns

    def randint(self, a, b):
        self.faces.append(super().randint(a, b))
        return self.faces[-1]


drawn = []
shrink = Image.Image.reduce


def keep(self, factor, box=None):
    drawn.append(shrink(self, factor, box))
    return drawn[-1]


def stop(*args, **kwargs):
    raise Done


Image.Image.reduce, Image.Image.quantize, A.random.Random = keep, stop, Tumbling

R = lambda base, momentum=(), **more: {"base": base, "momentum": list(momentum), "target": 8, "animate": "all", "rejected": False, **more}  # noqa: E731
SCENES = {
    "one": R([[9]]),
    "typical": R([[9], [10, 8], [3], [1], [6], [7]]),
    "cascade": R([[10, 10, 10, 4], [10, 2], [5], [10, 9], [1], [8], [10, 10, 3]]),
    "long_chain": R([[10] * 11 + [3], [5], [8]]),
    "big": R([[10, 3] if n % 4 == 0 else [n % 9 + 1] for n in range(30)]),
    "momentum": R([[9], [10, 8], [3]], [[10, 10, 2], [1], [8]]),
    "momentum_later": R([[9], [10, 8], [3]], [[10, 6], [4]], animate="momentum"),
    "nova": R([[7], [10, 7], [6]], target=7),
    "rejected": R([[8], [10, 3], [5], [1]], [[9], [10, 8], [4], [1]], animate="none", rejected=True),
    "passed": R([[8], [10, 3], [5], [1]], [[9], [10, 8], [4], [1]], animate="none"),
    "initiative": {"people": [["Low", [[2], [3]], 8], ["Mara Okafor the Great", [[9], [10, 8]], 8], ["Mid", [[8], [1]], 8]]},
    "initiative_big": {"people": [["Ana", [[2], [9], [10, 10, 8], [4], [7], [6]], 8], ["Boss", [[7]] * 7, 7], ["Tío", [[8]], 8]]},
    "initiative_sorted": {"people": [["Ana", [[9], [8]], 8], ["Bea", [[3]], 8]]},
}

shutil.rmtree(OUT, ignore_errors=True)
OUT.mkdir(parents=True)
for name, scene in SCENES.items():
    Tumbling.spins, Tumbling.faces = [], []
    drawn.clear()
    try:
        if "people" in scene:
            A.render_initiative([tuple(p) for p in scene["people"]], seed=1)
        else:
            A.render(scene["base"], scene["momentum"], target=scene["target"], animate=scene["animate"], seed=1,
                     momentum_state="rejected" if scene["rejected"] else "pending")
    except Done:
        pass
    kept = sorted({*range(0, len(drawn), 5), len(drawn) - 1})
    for f in kept:
        drawn[f].save(OUT / f"{name}-{f}.png")
    scene |= {"count": len(drawn), "kept": kept, "spins": Tumbling.spins, "faces": Tumbling.faces}
    print(f"{name}: {len(drawn)} frames")
(OUT / "scenes.json").write_text(json.dumps(SCENES))
