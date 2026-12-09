# For the Storyguide

The SG sets up the game once, starts each session thread, and can override anything the bot does automatically.

## Games and Session Threads

- `/game setup`, run in the campaign channel, starts the game there. Only an SG for that channel can run it, and the channel's permissions decide who that is.
- `/session start`, run in a thread, starts a canon session. `/session practice` starts a practice session, where rolls and Momentum work normally but Inspiration, injuries, and other changes stay in that thread. A session's type can't change once it starts.
- Starting a session sets its cast to every active character, sets Momentum to the number of players in the cast, pins a Momentum tracker the bot keeps updated, and refills the cast's Inspiration. `/session cast` adds or removes characters, for example when the party splits into two threads.
- `/scene new` gives each character in the cast 1 Inspiration, up to their maximum.
- `/session reset` redoes everything a new session does without leaving the thread. Momentum goes back to its starting value and Inspiration refills. Injuries stay. The bot shows you a preview with a Confirm button, then posts the reset in the thread with an Undo button only the SG can use.
- `/session end` closes the session. Open Momentum votes close, with unanswered voters counting as yes, and the bot offers to archive the thread. Starting a session again in the same thread begins a fresh one.
- `/momentum reset` puts just the pool back to its starting value, and `/momentum set` sets any number.

Rolls outside a session, in the main channel or a thread with no session, use sheets but never change Momentum or characters.

### Joining a Thread Already in Play

A session can start partway through a thread. The bot only tracks what happens after it starts, and earlier posts aren't affected.

1. Have each player import their sheet with `/sheet import`.
2. Run `/session start` or `/session practice` with `momentum` set to the pool the thread has now, and `refill_inspiration` turned off.
3. Match anything else to where the thread stands. `/inspiration set` sets a character's current Inspiration, and players use `/injury take` for any injuries they already have.

If the thread is private, add the bot to it first by mentioning it in the thread, so it can post there.

## What Only the SG Sees

Everything stays in the thread. Anything players shouldn't see is behind a 🔒 **SG** button that only works for you. When a player presses it, the bot tells them it's for the SG.

- **On rolls.** A roll with a hidden Difficulty or an opposing NPC gets an SG button. Press it to see the full outcome and the NPC's dice, privately. A failed roll that added Consolation also gets one, with an Undo button for that Momentum.
- **On secret Gifts.** When a player uses a secret Gift, the post doesn't name it. Its SG button shows you which Gift it was.
- **Undo buttons.** Undo buttons on posts, such as the one on a session reset or on Taken Out Momentum, only work for the SG.
- **`/log`.** Shows you the game's recent history privately: secret rolls, hidden results, sheet edits, status changes, Inspiration spends, rerolls, Momentum changes, and vote results. Add `character` to see one character's history.

Changes everyone should know about, like sheet edits and status changes, are posted in the channel where they happen, so the whole table sees them.

If you'd rather also have the history copied to a private channel as it happens, set one with `/game settings sg_log`. Turn it off with `sg_log_off`.

## Roll Requests

`/request` on its own opens a panel for building a roll request:

1. Pick who rolls. Every active character starts picked, and NPCs are in the list too.
2. Pick an Attribute and a Skill. The Skill list also has Origin, Role, and Society Path, and each character rolls their own Path of that type.
3. Set Difficulty and Complication with the − and + buttons, and turn on Hidden if players shouldn't see the Difficulty.
4. Press Opposed for an NPC rolling against them, and Note for what's at stake.
5. Check the preview, which shows each character's pool and dice, and press Send.

The bot posts the request with a Roll button for each character, and only that character's player can press it. Pressing it opens their panel already filled in, so they can add bonuses before rolling. They can't change the Difficulty or Complication you set.

The typed options still work as a shortcut, like `/request character: Rafa pool: Manipulation + Persuasion difficulty: 2`.

- **Hidden Difficulty.** Turn on `hidden`. The public result shows only the successes, and the roll's SG button shows you the full outcome.
- **Several characters.** Pick more than one in the panel. Typed, fill in `character2` and `character3`.
- **Opposed rolls.** In the panel, Opposed lets you pick an NPC from the roster along with their Attribute and Skill, or enter a one-off name and pool. Typed, fill in `opposed_by` and `opposed_pool`. The bot rolls the NPC's side when the player rolls, and the NPC's successes become the Difficulty, with a minimum of 1. The roll's SG button shows you the NPC's dice and the full comparison.

## Secret Rolls and NPCs

`/roll` on its own gives you a picker. Choose any character, including NPCs, to open their roll panel, or press One-off NPC and fill in a name and dice pool. Turn on Secret first and only you see the result, with nothing posted. The roll panel also has a Secret button when you open it. `/log` keeps secret rolls if you need them later.

NPCs can have full sheets, imported the same way as player characters. To load a sheet for a player, add the `owner` option so the character is theirs. Typed shortcuts work too, like `/roll pool: 6 name: Bouncer secret: True`.

## Momentum and Inspiration Controls

- The bot adds 1 Momentum on each failure and 2 on each botch. The roll's SG button has an Undo for it, for when you give a different Consolation.
- `/momentum add` with a reason covers the book's other sources, such as 1 Momentum when a Condition causes a failure or gets resolved early. A negative amount takes Momentum away.
- `/momentum undo` reverses the last change to the pool.
- `/inspiration give` returns Inspiration as a Consolation, or for rest or flux exposure. `/inspiration set` sets the exact amount.
- Your approval or veto settles any Momentum vote right away, and `/game settings` changes how long a vote waits before silence counts as a yes.

## Initiative

`/initiative all` rolls for every character in the session. On its own it opens a panel where you pick NPCs from the roster and add one-off NPCs with their pools, then press Roll initiative. Typing `npcs`, like `Thug 5, Boss 7`, skips the panel. It posts everyone in tick order. The group fills the slots and passes Focus by the book's rules.

## Storyguide Commands

| Command | What it does |
| --- | --- |
| `/game setup` | Starts the game in a campaign channel |
| `/game settings` | Changes how long Momentum votes wait, turns the dice animation on or off, and sets an optional SG log channel |
| `/log` | Shows you the game's recent history, including hidden results |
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
