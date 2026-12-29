# Storypath Roller in Rust

This is an unfinished port of the bot. It runs, but only `/roll`, `/help`, and the buttons on posts work so far. Use the Python version on `main`.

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
| `/roll`, `/help`, and the buttons on posts | Done, matches Python on random clicks |
| `/character` and `/sg` | Not started |
| Docker image | Test image, tagged `rust` |

`compare_bots.py` runs both bots against a stand-in for Discord. It sends them the same random clicks, and checks that they send the same messages and save the same data:

```
(cd rust && cargo build --release --example replay)
python rust/parity/compare_bots.py 1 1000
```

## Trying It

The image is `avsamano/storypath-roller:rust`. The branch never changes `latest` or the numbered versions. To run it next to the Python version:

1. Create a second application in the Discord Developer Portal, and invite its bot to a test server.
2. Stop the Python bot, copy its data folder, and start it again. The Rust version needs a game and characters that already exist, since it can't create them yet.
3. Create a second container from the `rust` tag. Give it its own name, the copied folder as `/data`, and the second bot's token.

Never point both bots at the same data folder.
