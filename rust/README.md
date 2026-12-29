# Storypath Roller in Rust

This is an unfinished port of the bot. It can't run yet. Use the Python version on `main`.

The Python version is the reference. A script records what it does, and the Rust tests have to give the same answers:

```
python rust/parity/make_cases.py
python rust/parity/make_sheets.py
python rust/parity/make_games.py
python rust/parity/make_frames.py
(cd rust && cargo test)
python rust/parity/make_games.py --check
```

| Part | Status |
| --- | --- |
| Dice and Momentum rules | Done, matches Python |
| Character sheets | Done, matches Python on thousands of good and broken sheets |
| Database | Done, and either version can open the other's file |
| Dice pictures | Done, with the same frames and timing as Python |
| Panels, buttons, and commands | Not started |
| Docker image | Not started |

This branch never publishes a Docker image until the port can run.
