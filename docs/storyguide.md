# For the Storyguide

The SG sets up the game once, starts each session thread, and can override anything the bot does automatically.

## Games and Session Threads

- `/game setup`, run in the campaign channel, starts the game there and picks an SG log channel. Only an SG for that channel can run it, and the channel's permissions decide who that is. The log is a private channel where the bot sends secret rolls, hidden results, sheet changes, and undo buttons.
- `/session start`, run in a thread, starts a canon session. `/session practice` starts a practice session, where rolls and Momentum work normally but Inspiration, injuries, and other changes stay in that thread. A session's type can't change once it starts.
- Starting a session sets its cast to every active character, sets Momentum to the number of players in the cast, pins a Momentum tracker the bot keeps updated, and refills the cast's Inspiration. `/session cast` adds or removes characters, for example when the party splits into two threads.
- `/scene new` gives each character in the cast 1 Inspiration, up to their maximum.
- `/session reset` redoes everything a new session does without leaving the thread. Momentum goes back to its starting value and Inspiration refills. Injuries stay. The bot shows a preview with a Confirm button, then posts the change to the SG log with an Undo button.
- `/session end` closes the session. Open Momentum votes close, with unanswered voters counting as yes, and the bot offers to archive the thread. Starting a session again in the same thread begins a fresh one.
- `/momentum reset` puts just the pool back to its starting value, and `/momentum set` sets any number.

Rolls outside a session, in the main channel or a thread with no session, use sheets but never change Momentum or characters.

### Joining a Thread Already in Play

A session can start partway through a thread. The bot only tracks what happens after it starts, and earlier posts aren't affected.

1. Have each player import their sheet with `/sheet import`.
2. Run `/session start` or `/session practice` with `momentum` set to the pool the thread has now, and `refill_inspiration` turned off.
3. Match anything else to where the thread stands. `/inspiration set` sets a character's current Inspiration, and players use `/injury take` for any injuries they already have.

If the thread is private, add the bot to it first by mentioning it in the thread, so it can post there.

## Roll Requests

`/request` asks a character to roll. You set the pool, Difficulty, Complication, and a note, and the bot posts it with a Roll button only that player can press. Pressing it opens their panel already filled in, so they can add bonuses before rolling. They can't change the Difficulty or Complication you set.

- **Hidden Difficulty.** Turn on `hidden`. The public result shows only the successes, and the full outcome goes to your SG log.
- **Several characters.** Fill in `character2` and `character3`, and each gets their own button.
- **Opposed rolls.** Fill in `opposed_by` with the NPC's name and `opposed_pool` with their dice. The bot rolls the NPC's side when the player rolls, and the NPC's successes become the Difficulty, with a minimum of 1. The full comparison goes to your SG log.

## Secret Rolls and NPCs

`/roll` with `secret` turned on sends the result only to your SG log. NPCs can have full sheets, imported the same way as player characters, and you can roll as any of them. To load a sheet for a player, add the `owner` option so the character is theirs. For a one-off NPC, a plain pool and a name are enough, as in `/roll pool: 6 name: Bouncer`.

## Momentum and Inspiration Controls

- The bot adds 1 Momentum on each failure and 2 on each botch, and posts an Undo button in your SG log. Use it when you give a different Consolation.
- `/momentum add` with a reason covers the book's other sources, such as 1 Momentum when a Condition causes a failure or gets resolved early. A negative amount takes Momentum away.
- `/momentum undo` reverses the last change to the pool.
- `/inspiration give` returns Inspiration as a Consolation, or for rest or flux exposure. `/inspiration set` sets the exact amount.
- Your approval or veto settles any Momentum vote right away, and `/game settings` changes how long a vote waits before silence counts as a yes.

## Initiative

`/initiative all` rolls for every character in the session, plus any NPCs you list in `npcs`, like `Thug 5, Boss 7`. It posts everyone in tick order. The group fills the slots and passes Focus by the book's rules.

## Storyguide Commands

| Command | What it does |
| --- | --- |
| `/game setup` | Starts the game in a campaign channel and sets the SG log channel |
| `/game settings` | Changes how long Momentum votes wait |
| `/session start` | Starts a canon session in a thread |
| `/session practice` | Starts a practice session whose changes stay in the thread |
| `/session cast` | Adds or removes characters from the session |
| `/session reset` | Redoes a new session's resets without leaving the thread |
| `/session end` | Ends the session and settles open votes |
| `/scene new` | Starts a scene and returns 1 Inspiration to each character in the cast |
| `/request` | Asks one to three characters to roll |
| `/momentum add`, `set`, `reset`, `undo` | Changes the pool by hand |
| `/inspiration give` / `/inspiration set` | Returns Inspiration, or sets a character's current amount |
| `/initiative all` | Rolls initiative for the scene |
| `/roster list`, `set`, `owner` | Changes character status and ownership |
| `/sheet import`, `edit` | Imports or edits any sheet, including NPCs |
