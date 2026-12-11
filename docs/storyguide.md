# For the Storyguide

Everything the SG does runs from one command, `/sg`. It opens a private panel only you can see, and results post in the thread for the table. Only an SG for the campaign channel can open it. See [Identity and Permissions](permissions.md) for how the bot knows who that is.

## The SG Panel

The top of the panel is a summary card:

- **Session**: canon, practice, or none in this thread
- **Momentum**: the pool, out of its cap
- **Players**: active characters, plus anyone away
- **Waiting**: open Momentum votes, and roll requests nobody has rolled yet

![The SG panel: session, Momentum, players, and anything waiting, with six buttons below](images/sg-panel.png)

Below it are six buttons:

| Button | What it opens |
| --- | --- |
| Session | Start, New Scene, Cast, Reset, and End |
| Rolls | Request a Roll, and SG Roll for NPCs and secret rolls |
| Initiative | Rolls initiative for the scene |
| Momentum | Add, Remove, Set, Reset, and Undo Last |
| Players | The roster, each character's status and owner, and importing sheets |
| Settings | Vote timer, dice animation, the SG log channel, and the game's history |

Every screen has a Back button, and a note at the top confirms what your last click did. Initiative and Momentum need a session in the thread, so they're grayed out without one. A panel closes after 14 minutes without a click. Run `/sg` again for a fresh one.

## Setting Up a Game

Run `/sg` in the campaign channel. With no game there yet, the panel shows a **Set Up Game** button. After that, players run `/character` to import their sheets.

## Session Threads

Sessions run in threads under the campaign channel, so run `/sg` in the thread and open **Session**.

- **Start** opens a short setup screen. Pick Canon or Practice, and press Start. A practice session works normally, but Inspiration, injuries, and other changes stay in that thread. A session's type can't change once it starts.
- Starting a session sets its cast to every active character, sets Momentum to the number of players in the cast, pins a Momentum tracker the bot keeps updated, and refills the cast's Inspiration.
- **New Scene** gives each character in the cast 1 Inspiration, up to their maximum, with an optional scene title.
- **Cast** adds or removes characters, for example when the party splits into two threads.
- **Reset** redoes everything a new session does without leaving the thread. Momentum goes back to its starting value and Inspiration refills. Injuries stay. You see a preview first, and the post in the thread has an Undo button only the SG can use.
- **End** closes the session. Open Momentum votes close, with unanswered voters counting as yes, and the bot offers to archive the thread. Starting a session again in the same thread begins a fresh one.

![The post when a session starts, listing Momentum, the cast, and Inspiration](images/session-start.png)

Rolls outside a session, in the main channel or a thread with no session, use sheets but never change Momentum or characters.

### Joining a Thread Already in Play

A session can start partway through a thread. The bot only tracks what happens after it starts, and earlier posts aren't affected.

1. Have each player import their sheet with `/character`.
2. On the Start screen, use Mom − and + to set the pool the thread has now, and turn off Refill Insp. so everyone keeps their current Inspiration.
3. Match anything else to where the thread stands. Under Players, pick a character and press Open Character to set their Inspiration or injuries.

If the thread is private, add the bot to it first by mentioning it in the thread, so it can post there.

## What Only the SG Sees

Everything stays in the thread. Anything players shouldn't see is behind a 🔒 **SG** button that only works for you. When a player presses it, the bot tells them it's for the SG.

- **On rolls.** A roll with a hidden Difficulty or an opposing NPC gets an SG button. Press it to see the full outcome and the NPC's dice, privately. With a hidden Difficulty, players can't see how many extra successes they have, so tell them what they can spend. A failed roll that added Consolation also gets one, with an Undo button for that Momentum.
- **On secret Gifts.** When a player uses a secret Gift, the post doesn't name it. Its SG button shows you which Gift it was.
- **Undo buttons.** Undo buttons on posts, such as the one on a session reset or on Taken Out Momentum, only work for the SG.
- **History.** Settings → History shows you the game's recent history privately: secret rolls, hidden results, sheet changes, status changes, Inspiration spends, rerolls, Momentum changes, and vote results. A menu filters it to one character.

![A roll with a hidden Difficulty showing only the success count, and the SG's private view of the full result](images/sg-view.png)

Changes everyone should know about, like sheet replacements and status changes, are posted in the channel where they happen, so the whole table sees them.

If you'd rather also have the history copied to a private channel as it happens, pick one in Settings. Log Channel Off stops it.

## Roll Requests

Rolls → **Request a Roll** builds a request:

1. Pick who rolls. Every active character starts picked, and NPCs are in the list too.
2. Pick an Attribute and a Skill. The Skill list also has Origin, Role, and Society Path, and each character rolls their own Path of that type.
3. Press Options to set Difficulty and Complication, turn on Hidden if players shouldn't see the Difficulty, add a Note for what's at stake, or set up an opposed roll.
4. Check the preview, which shows each character's pool and dice, and press Send.

![The request panel with two characters picked, and the request it posts with a Roll button for each](images/request.png)

The bot posts the request with a Roll button for each character, and only that character's player can press it. Pressing it opens their roll panel already filled in, so they can add bonuses before rolling. They can't change the Difficulty or Complication you set.

If someone forgot a bonus, like an Edge that fits the scene, press **Add Bonus** on their result and pick it from their sheet, or press Other Bonus for one that isn't there. On an opposed roll you also get a button to add a bonus to the NPC's side, which can change who wins. The result, any Momentum it earned, and a hidden result's SG view all update. With a hidden Difficulty, the player who adds a bonus doesn't see the new result.

- **Hidden Difficulty.** The public result shows only the successes, and the roll's SG button shows you the full outcome.
- **Opposed rolls.** Pick an NPC from the roster along with their Attribute and Skill, or enter a one-off name and pool. The bot rolls the NPC's side when the player rolls, and the NPC's successes become the Difficulty, with a minimum of 1. The roll's SG button shows you the NPC's dice and the full comparison.

## Secret Rolls and NPCs

Rolls → **SG Roll** opens a picker, and so does `/roll` for an SG. Choose any character, including NPCs, to open their roll panel, or press One-off NPC and fill in a name and dice pool. Turn on Secret first and only you see the result, with nothing posted. The roll panel also has a Secret button on its Adjust page. History keeps secret rolls if you need them later.

NPCs can have full sheets. Under Players, press Import Sheet, leave the owner empty, and upload the file.

## Momentum and Inspiration Controls

- The bot adds 1 Momentum on each failure and 2 on each botch. The roll's SG button has an Undo for it, for when you give a different Consolation.
- **Add** and **Remove**, on the Momentum screen, take an amount and a reason. They cover the book's other sources, such as 1 Momentum when a Condition causes a failure or gets resolved early.
- **Set** sets any number, **Reset** puts the pool back to its starting value, and **Undo Last** reverses the last change.
- To return Inspiration as a Consolation, or for rest or flux exposure, pick the character under Players, press Open Character, then Inspiration → Set.
- Your approval or veto settles any Momentum vote right away. Settings → Vote Timer changes how long a vote waits before silence counts as a yes.

## Players and NPCs

**Players** lists every character with their status and owner. Pick one to:

![The Players screen listing each character's status and owner](images/sg-players.png)


- change their status: active, away, retired, NPC, or dead. See [Roster](roster.md).
- give them to a different player, or make them an NPC
- press **Open Character** for the same panel players get, with their Inspiration, injuries, rolls, and sheet

**Import Sheet** loads a sheet for someone else. Pick the player it belongs to, or leave it empty for an NPC, then upload the file. **Get Template** sends you the blank template and instructions.

## Initiative

**Initiative** rolls for every character in the session. Pick NPCs from the roster and add one-off NPCs with their pools, then press Roll. It posts everyone in tick order, with an animation that rolls everyone's dice on a row each, then slides the rows into tick order. The group fills the slots and passes Focus by the book's rules.

![An initiative post: everyone's dice roll on a row each, then the rows slide into tick order](images/initiative.gif)

## Commands

| Command | What it does |
| --- | --- |
| `/sg` | The SG panel, or Set Up Game in a new campaign channel |
| `/roll` | The SG roll picker: any character, a one-off NPC, or a secret roll |
| `/character` | Your own character, if you also play one |
| `/help` | A short guide to the bot |
