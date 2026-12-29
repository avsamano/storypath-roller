"""Record what the Python version does, for the Rust tests to match.

Run from the repository root: python rust/parity/make_cases.py
"""

import json
import random
import sys
from dataclasses import asdict
from pathlib import Path

sys.path.insert(0, ".")
from storypath_roller import dice, momentum  # noqa: E402

rng = random.Random(8)


class Recorder(random.Random):
    """Rolls faces, with extra 10s and 1s so explosions and botches come up often, and remembers them."""

    def __init__(self):
        super().__init__()
        self.faces = []

    def randint(self, a, b):
        self.faces.append(rng.choice([1, 1, 10, 10, *range(1, 11)]))
        return self.faces[-1]


rolls = []
for n in range(20_000):
    spec = dice.RollSpec(
        label=f"Roll {n} “é”", pool=rng.choice([0, 1, 1, 2, 3, 5, 8, 12, 70, -2]), target=rng.choice([7, 8, 8]),
        again=rng.choice([9, 10, 10, 11]), enhancement=rng.randint(0, 4), enhancement_notes=["Gear +1"] * (n % 2),
        difficulty=rng.randint(-1, 5), difficulty_hidden=n % 3 == 0,
        complications=[rng.randint(-1, 3) for _ in range(rng.randint(0, 3))],
        momentum=rng.choice([0, 0, 1, 3]), note="note" * (n % 2), skill="enigmas")
    faces = Recorder()
    result = dice.perform(spec, faces)
    rolls.append({"spec": asdict(spec), "faces": faces.faces, "result": result.to_dict(),
                  "without": asdict(result.outcome(False)), "with": asdict(result.outcome(True)),
                  "text": dice.format_chains(result.base)})

pools = [{"pool": p, "amount": a, "players": n, "add": momentum.add(p, a, n), "cap": momentum.cap(n),
          "start": momentum.starting_pool(n), "spend": momentum.max_spend(p)}
         for p in range(-2, 25) for a in range(-3, 6) for n in range(-1, 8)]
consolation = [[f, b, momentum.consolation(f, b)] for f in (False, True) for b in (False, True)]

out = Path("rust/target/parity")
out.mkdir(parents=True, exist_ok=True)
(out / "rules.json").write_text(json.dumps({"rolls": rolls, "pools": pools, "consolation": consolation}))
print(f"{len(rolls)} rolls and {len(pools)} pools recorded")
