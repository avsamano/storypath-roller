# Storypath Roller

A Discord bot for Trinity Continuum play-by-post games. It rolls dice by the core book's rules, reads each character's sheet, and keeps track of Momentum, Inspiration, and injuries.

The first release covers Talents.

## Features

- A click-through roll panel that builds your pool from your sheet, plus a typed shortcut
- Rolls by the book, with 10-again, target numbers by tier, Enhancement only on a success, and the degree of success
- Character sheets loaded from a simple template file, with secret items hidden from other players
- A group Momentum pool per session, with a vote on every spend that never holds up the dice
- Inspiration, Gifts, and injuries that show up only when they matter
- Roll requests from the Storyguide, with hidden Difficulty, opposed rolls, and secret rolls
- Player and character statuses for away, retired, dead, and NPC characters
- Practice sessions that never change the real characters, and a roll history nobody can edit

## Example

```
🎲 Mara · Presence + Persuasion · 6 dice
"Talking the bouncer down"
Dice: [10→7] [9] [7] [5] [3] [1]
Result: 2 + 1 Enhancement = 3 vs Difficulty 2. Competent success, 1 extra to spend
Momentum 4/12
```

## Quick Start

1. Create a bot in the [Discord Developer Portal](https://discord.com/developers/applications) and copy its token.
2. Copy `.env.example` to `.env` and paste the token after `DISCORD_TOKEN=`.
3. Run `docker compose up -d --build`.
4. Invite the bot with the `bot` and `applications.commands` scopes. Give it View Channels, Send Messages, Send Messages in Threads, Embed Links, Attach Files, Read Message History, and Pin Messages in your campaign channels.
5. In each campaign channel's own permissions, allow Manage Threads for that campaign's Storyguide.
6. The Storyguide runs `/game setup` in the campaign channel and picks a private SG log channel.
7. Each player fills in the character template and loads it with `/sheet import`.
8. The Storyguide runs `/session start` in a thread, and players type `/roll`.

Commands can take up to an hour to appear the first time. Setting `DEV_GUILD_ID` in `.env` to your server's ID makes them appear right away, which helps while testing.

## How Roles Work

Each campaign lives in its own channel. A person is that campaign's Storyguide when the channel's own permissions allow them Manage Threads, directly or through a role. Server-wide permissions, including Administrator, don't count, so admins aren't Storyguides everywhere.

Anyone who can post in a campaign channel can import a character there. A character belongs to whoever imported it, unless the Storyguide names another owner. Characters the Storyguide imports without an owner are NPCs.

## Commands

### Players

| Command | What it does |
| --- | --- |
| `/roll` | Opens the roll panel, or rolls a typed pool like `Presence + Persuasion` |
| `/sheet template` | Sends the blank character template |
| `/sheet import` | Loads a filled-in template |
| `/sheet view` | Shows a sheet, privately or to the channel with secrets hidden |
| `/sheet edit` | Changes one Attribute or Skill, like a Tweak |
| `/sheet export` | Downloads a character's template file |
| `/momentum show` | Shows the session's pool |
| `/momentum spend` | Spends Momentum on a Skill Trick or anything else, with a vote |
| `/inspiration show` | Shows Inspiration and injuries |
| `/inspiration spend` | Spends Inspiration on Dramatic Editing and the like |
| `/gift` | Uses a Gift and spends its Inspiration |
| `/injury take` / `/injury heal` | Fills or clears an Injury Condition box |
| `/initiative roll` | Rolls initiative |
| `/rolls` | Shows a character's recent rolls |
| `/status away` / `/status back` | Marks your character away or back |

Roll results have buttons for adding Momentum after the roll, voting on a spend, and rerolling when an Edge allows it.

### Storyguide

| Command | What it does |
| --- | --- |
| `/game setup` | Starts the game in a campaign channel and sets the SG log channel |
| `/game settings` | Changes how long Momentum votes wait |
| `/session start` | Starts a canon session in a thread |
| `/session practice` | Starts a practice session whose changes stay in the thread |
| `/session cast` | Adds or removes characters from the session |
| `/session reset` | Redoes a new session's resets without leaving the thread |
| `/session end` | Ends the session and settles open votes |
| `/scene new` | Starts a scene, and each character regains 1 Inspiration |
| `/request` | Asks characters to roll, with Difficulty, Complications, hidden Difficulty, or an opposing NPC |
| `/momentum add`, `set`, `reset`, `undo` | Changes the pool by hand |
| `/inspiration give` | Returns Inspiration to a character |
| `/initiative all` | Rolls initiative for the session and any NPCs |
| `/roster list`, `set`, `owner` | Changes character status and ownership |
| `/roll` with `secret` or `name` | Rolls privately to the SG log, or as a one-off NPC |

## Character Template

Every character loads from one YAML file, whatever their sheet looks like. The blank template is in [`storypath_roller/data/character-template.yaml`](storypath_roller/data/character-template.yaml), and [`examples/mara.yaml`](examples/mara.yaml) is a filled-in example. Add `secret: true` to any item that other players shouldn't see.

To translate a sheet with an AI assistant, give it your sheet, the blank template, and this prompt:

```
Fill in this Storypath Roller character template from my character sheet. Keep the template's format exactly. Use only numbers and text from my sheet. Leave a field blank if my sheet doesn't say. Mark secret: true on anything my sheet marks as player knowledge or secret. List anything you weren't sure about at the end, outside the file.
```

## Rules Notes

The bot follows the Trinity Continuum Core Rulebook. A few calls it makes where the book leaves room:

- Each session started in a thread counts as one game for Momentum, sized by the players in that session's cast.
- Momentum spends roll right away. The extra dice show as pending until the vote passes or fails. An SG's vote settles it at once, and silence counts as yes after 24 hours.
- In an opposed roll from `/request`, the NPC's successes set the Difficulty, with a minimum of 1. A tie goes to the player.
- Rolls outside a session use sheets but don't change Momentum or characters.

## Data and Backups

Everything lives in one SQLite file, `data/storypath.db` with the default compose file. Back it up regularly. Copying it while the bot is stopped is safest. To move hosts, copy that file to the new machine and start the container with it.

## Development

```
pip install -e ".[dev]"
pytest
```

Run the bot outside Docker with `DISCORD_TOKEN=... python -m storypath_roller`.

## Roadmap

Mixed actions, complex actions, bonds, teamwork rolls, full initiative tracking, Defense rolls, attacks, Conditions and Fields, Scale, Path connection tracking, Wealth spending, experience, official sheet PDF import, Psion and Nova support, roll statistics, a web sheet viewer, SG player characters, and assistant SGs.

## Legal

Trinity Continuum and Storypath are trademarks of Onyx Path Publishing. This is an unofficial fan project, not affiliated with or endorsed by Onyx Path. The bot applies the rules but doesn't include the rules text, so you'll need the Trinity Continuum Core Rulebook.

Released under the [MIT License](LICENSE).
