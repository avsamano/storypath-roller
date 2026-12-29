# Storypath Roller in Rust

This is a port of the bot that does everything the Python version does. It's still being tested, so use the Python version on `main` for a real game.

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
| All four commands and the buttons on posts | Done, matches Python on random clicks |
| Docker image | Test image, tagged `rust` |

`compare_bots.py` runs both bots against a stand-in for Discord. It sends them the same random clicks, and checks that they send the same messages and save the same data:

```
(cd rust && cargo build --release --example replay)
python rust/parity/compare_bots.py 1 1000
```

## Trying It

The image is `avsamano/storypath-roller:rust`. The branch never changes `latest` or the numbered versions. To run it next to the Python version:

1. Create a second application in the Discord Developer Portal, and invite its bot to a test server.
2. Create a second container from the `rust` tag. Give it its own name, its own empty folder as `/data`, and the second bot's token.
3. To bring your game along, stop the Python bot, copy its data folder, start it again, and use the copy as `/data`.

Never point both bots at the same data folder.
