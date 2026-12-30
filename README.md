# Storypath Roller

A Discord bot for Trinity Continuum play-by-post games. It rolls dice by the core book's rules, reads each character's sheet, and keeps track of Momentum, Inspiration, and injuries.

It currently covers Talents.

<img src="https://raw.githubusercontent.com/avsamano/storypath-roller/main/docs/images/roll-post.gif" alt="A roll posted in a Discord thread: the dice tumble and land, and the result card shows a Competent success" width="420"> <img src="https://raw.githubusercontent.com/avsamano/storypath-roller/main/docs/images/character-panel.png" alt="The character panel, with Inspiration, health, and Momentum at a glance and buttons below" width="420">

## Features

- Four commands, each opening a private click-through panel: `/roll`, `/character`, `/sg`, and `/help`
- A roll panel that builds your pool from your sheet
- Animated dice that tumble and land on each roll, with explosions in waves, chains marked, and amber Momentum dice
- Rolls by the book, with 10-again, target numbers by tier, Enhancement only on a success, and the degree of success
- Character sheets loaded from a simple template file, with secret items hidden from other players
- A group Momentum pool per session, with a vote on every spend that never holds up the dice
- A character panel with Inspiration, Gifts, injuries, and Momentum at a glance, plus guided sheet import with an AI prompt
- A Storyguide panel for sessions, roll requests, NPC and secret rolls, initiative, Momentum, and players, with hidden Difficulty and opposed rolls
- Player and character statuses for away, retired, dead, and NPC characters
- Practice sessions that never change the real characters, and a roll history nobody can edit

## Example

```
🎲 Mara · Manipulation + Persuasion · 6 dice
"Bluffing past the bouncer"
Competent success
2 successes + 2 Enhancement = 4 vs Difficulty 3
• 1 extra success to spend, like on a Stunt to complicate, enhance, or defend
Dice: [10→7] [9] [7] [5] [3] [1]
Momentum 4/6
```

## Quick Start

1. Create a bot in the [Discord Developer Portal](https://discord.com/developers/applications) and copy its token.
2. Run the `avsamano/storypath-roller` image from Docker Hub with `DISCORD_TOKEN` set to that token and a folder mapped to `/data`. [Installing and Hosting](https://github.com/avsamano/storypath-roller/wiki/Installing-and-Hosting) covers Docker apps, Compose, and the command line.
3. Invite the bot and give it permissions in your campaign channels.
4. In each campaign channel's own permissions, allow Manage Threads for that campaign's Storyguide.
5. The Storyguide runs `/sg` in the campaign channel and presses Set Up Game.
6. Each player runs `/character`, gets the [character template](https://github.com/avsamano/storypath-roller/wiki/Character-Template), and imports it.
7. The Storyguide starts a session from `/sg` in a thread, and players type `/roll`.

## Documentation

The full docs are on the [Wiki](https://github.com/avsamano/storypath-roller/wiki). They're built from the [`docs/`](https://github.com/avsamano/storypath-roller/tree/main/docs) folder, so edit them there.

| Page | What it covers |
| --- | --- |
| [Rules](https://github.com/avsamano/storypath-roller/wiki/Rules) | Every rule the bot applies, with core book page numbers |
| [For Players](https://github.com/avsamano/storypath-roller/wiki/For-Players) | The roll panel, Momentum votes, Inspiration, Gifts, injuries, and sheets |
| [For the Storyguide](https://github.com/avsamano/storypath-roller/wiki/For-the-Storyguide) | Session threads, roll requests, secret rolls, NPCs, and overrides |
| [Roster](https://github.com/avsamano/storypath-roller/wiki/Roster) | Player and character statuses, and how they affect Momentum and votes |
| [Identity and Permissions](https://github.com/avsamano/storypath-roller/wiki/Identity-and-Permissions) | How the bot tells SGs from players in each campaign channel |
| [Character Template](https://github.com/avsamano/storypath-roller/wiki/Character-Template) | The sheet file format, and translating a sheet by hand or with AI |
| [Installing and Hosting](https://github.com/avsamano/storypath-roller/wiki/Installing-and-Hosting) | Running the bot, server permissions, backups, and moving hosts |
| [Roadmap](https://github.com/avsamano/storypath-roller/wiki/Roadmap) | Features planned for later versions |

## Development

The bot is written in Rust. `rustup` installs the version named in `rust-toolchain.toml` by itself.

```
cargo test --workspace
DISCORD_TOKEN=your-token STORYPATH_DB=storypath.db cargo run --release
```

The first command runs the tests, and the second runs the bot outside Docker. The code is in `src/`:

| File | What it holds |
| --- | --- |
| `dice.rs`, `momentum.rs` | The dice and Momentum rules |
| `sheet.rs`, `yaml.rs` | Loading, checking, and changing character sheets |
| `db.rs`, `schema.sql` | SQLite storage |
| `permissions.rs` | Deciding who's an SG |
| `game.rs` | Shared actions like rolling, votes, and Consolation |
| `roll_panel.rs`, `character_panel.rs`, `sg_panel.rs` | The `/roll`, `/character`, and `/sg` panels |
| `request_panel.rs`, `spend_panel.rs`, `initiative.rs` | The screens those panels open |
| `panel.rs`, `buttons.rs` | How panels work, and the buttons on posted messages |
| `render.rs`, `message.rs` | How results and posts read |
| `animation.rs`, `canvas.rs` | The dice pictures |
| `bot.rs`, `discord.rs` | The connection to Discord and the regular chores |

The tests click through the real bot. `testkit/` has a stand-in for Discord that keeps messages, checks them against Discord's limits, and lets a test press buttons by name. One test presses everything at random. `tests/recorded/` has results from version 0.4.5, which was written in Python, to keep the rules, pictures, and saved data the same.

The tests also run on GitHub for every push to `main` and every pull request. Publishing a release runs them again, checks that the tag matches the version in `Cargo.toml`, and then builds and publishes the Docker image. If either check fails, nothing is published.

The pictures in this README and the docs come from the bot's own output. When a change to `main` affects how posts, panels, or dice look, the Remake docs images workflow remakes them and commits any that changed. To make them locally, run `cargo run -p tools -- pictures`, which needs Chrome or Chromium.

## Legal

Trinity Continuum and Storypath are trademarks of Onyx Path Publishing. This is an unofficial fan project, not affiliated with or endorsed by Onyx Path. The bot applies the rules but doesn't include the rules text, so you'll need the Trinity Continuum Core Rulebook.

Copyright (C) 2026 avsamano. Released under the [GNU Affero General Public License v3.0](https://github.com/avsamano/storypath-roller/blob/main/LICENSE). You can use, change, and share it. If you run a changed version for other people, including as a Discord bot in your server, you must offer them its source code under the same license. The dice font is DejaVu Sans Bold, under its own free license in [`assets/fonts`](https://github.com/avsamano/storypath-roller/blob/main/assets/fonts/LICENSE-DejaVu.txt).
