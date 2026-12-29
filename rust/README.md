# Storypath Roller in Rust

This is an unfinished port of the bot. It can't run yet. Use the Python version on `main`.

The Python version is the reference. A script records what it does, and the Rust tests have to give the same answers:

```
python rust/parity/make_cases.py
cd rust && cargo test
```

| Part | Status |
| --- | --- |
| Dice and Momentum rules | Done, matches Python |
| Character sheets | Not started |
| Database | Not started |
| Dice pictures | Not started |
| Panels, buttons, and commands | Not started |
| Docker image | Not started |

This branch never publishes a Docker image until the port can run.
