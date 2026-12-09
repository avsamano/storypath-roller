# For Players

Type `/roll`, click through a panel only you can see, and press Roll. The result posts in the thread you rolled in.

## Rolling With the Panel

The panel has a main page and a More page, since Discord limits a message to five rows of controls.

1. On the main page, pick a saved roll from your sheet, like "Negotiate a deal," or pick an Attribute and a Skill. The Skill list also holds your Paths, for rolls on a Path connection.
2. Use the Enh and Mom buttons for extra Enhancement and for Momentum.
3. Press More for everything else:
    - The Bonuses list holds everything on your sheet with an Enhancement value, such as specialties, Edges, gear, weapons, and contacts. Pick the ones that apply, and the bot adds them up.
    - The Facet list spends 1 Inspiration to add that Facet's rating as Enhancement.
    - Buttons change extra dice, Difficulty, Complication, and 10-again, 9-again, or 8-again. Leave Difficulty alone if you don't know it.
    - Your injury penalty shows up here only when you're hurt.
4. Press Note to say what you're attempting.
5. Press Roll.

The panel shows your pool as you click, such as "Manipulation + Persuasion: 7 dice, Enhancement +1, Difficulty 2."

For speed, a typed shortcut does the same thing: `/roll pool: Presence + Persuasion enh: 1 diff: 2 note: Talking the bouncer down`. The `facet`, `momentum`, `injured`, and `again` options work there too. For a plain pool, type `/roll pool: 7`.

## What a Result Shows

```
🎲 Mara · Presence + Persuasion · 6 dice
"Talking the bouncer down"
Dice: [10→7] [9] [7] [5] [3] [1]
Result: 2 + 1 Enhancement = 3 vs Difficulty 2. Competent success, 1 extra to spend
Momentum 4/12
```

Above the result, an animation shows the dice tumbling and landing. Successes glow, 1s turn red, and a 10 bursts and adds its bonus die. Momentum dice are amber. The SG can turn the animation off for the game.

A rerolled 10 shows as 10→ and the new die. Nobody can edit or delete a posted roll. Each result also posts as one plain line of text, so session-recap bots that import the thread pick it up. In a practice session, both are labeled practice.

## Spending Momentum

The book says the table agrees before anyone spends Momentum. In play-by-post that vote can take a day, so the dice roll first and the vote settles which result counts.

1. Set Momentum in the panel and press Roll. You can spend up to half the pool.
2. All the dice roll at once. The Momentum dice show separately, marked pending, and the result shows the outcome with and without them.
3. The Momentum you spent is set aside so nobody else can spend it while the vote runs.
4. If the vote passes, the Momentum dice count. If it's rejected, they drop out and the Momentum goes back in the pool.

If you didn't spend Momentum before rolling, the result has a Spend Momentum button that adds the extra dice the same way. `/momentum spend` covers Skill Tricks and anything else that costs Momentum. On its own it opens a panel: pick a Skill Trick from your sheet and the bot fills in the cost, or set an amount and type a reason, then press Start vote. The typed options `amount`, `reason`, and `skill_trick` do the same without the panel.

Each player in the session and the SG get Approve and Reject buttons, and the player spending counts as a yes. Any Reject stops the spend. An SG's approval or veto settles the vote right away. Anyone who hasn't voted after 24 hours counts as a yes, and the bot reminds them halfway through. Away players don't get a vote.

## Rerolls

Some Edges let you reroll, such as Weak Spots. Press Reroll on your result and name the Edge. The bot rolls the pool again, keeps the original dice on the post crossed out, and notes which Edge you used. Each roll can be rerolled once.

## Inspiration and Gifts

`/gift` lists your Gifts. Picking one takes its Inspiration cost, if it has one, and posts that you used it. A Gift that adds Enhancement also shows in the roll panel's Bonuses list. Gifts marked secret post without their name, and only the SG can see which one it was. `/inspiration spend` covers Dramatic Editing, Extraordinary Effort, Talented Defense, and anything else. `/inspiration show` shows what you have left and your injury boxes.

## Injuries

When you're hurt, `/injury take` lets you pick which open box to fill, as the rules allow. The roll panel then offers your worst penalty as a Complication. `/injury heal` clears a box after rest or first aid. Taking an injury with no boxes left marks you Taken Out and adds 3 Momentum.

## Your Sheet

`/sheet import` loads a filled-in [character template](character-template.md). `/sheet view` shows your sheet to you, or to the channel with secret items hidden. `/sheet edit` changes one Attribute or Skill, like the Tweak at the start of a session that shifts one dot. `/sheet export` downloads your current template file. The SG gets a note whenever a sheet changes.

## Player Commands

| Command | What it does |
| --- | --- |
| `/roll` | Opens the roll panel, or rolls a typed pool |
| `/initiative roll` | Rolls your initiative |
| `/momentum show` | Shows the pool |
| `/momentum spend` | Starts a vote to spend Momentum |
| `/gift` | Uses a Gift and takes its Inspiration |
| `/inspiration show` / `/inspiration spend` | Shows or spends Inspiration |
| `/injury take` / `/injury heal` | Takes or heals an Injury Condition |
| `/sheet template`, `import`, `view`, `edit`, `export` | Works with your sheet |
| `/rolls` | Shows a character's roll history |
| `/status away` / `/status back` | Marks your character away or back |
| `/help` | Lists the commands |
