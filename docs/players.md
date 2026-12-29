# For Players

You need two commands. `/character` is your home panel, and `/roll` opens the roll panel. Both open privately, so only you see them. Results post in the thread for everyone.

## Your Character Panel

Run `/character` in the campaign channel or a session thread. The top of the panel shows the basics at a glance:

- **Status**, such as Active or Away
- **Inspiration**, current out of your maximum
- **Health**, your worst injury and its penalty
- **Momentum**, the session pool, when you're in a session thread

![The character panel: status, Inspiration, health, and Momentum, with six buttons below](images/character-panel.png)

Below that are six buttons:

| Button | What it does |
| --- | --- |
| 🎲 Roll | Opens the roll panel for this character |
| Inspiration | Spends Inspiration, or uses a Gift from a list |
| Injuries | Takes or heals a Condition |
| Momentum | Starts a vote to spend Momentum, such as on a Skill Trick |
| Sheet | Views, downloads, or replaces your sheet, manages your saved roll setups, or gets the blank template |
| More | Rolls initiative with the dice animation, shows your roll history, or marks you away or back |

Every screen past the first has a Back button. If you have more than one character in the game, a menu at the top switches between them.

A panel closes after 14 minutes without a click, since Discord stops letting bots update it after that. Run the command again for a fresh one.

## Getting Your Character In

The first time you run `/character`, it walks you through it:

![The panel before you have a character, with Import Sheet and Get Template buttons](images/character-new.png)


1. Press **Get Template**. The bot sends you the blank file, short instructions, and a prompt for having an AI fill it in from your existing sheet.
2. Fill in the template, by hand or with an AI. Only your name, Attributes, and Skills are required. See [Character Template](character-template.md) for every field.
3. Press **Import Sheet** and drop the file into the pop-up.

To update your character later, open **Sheet**:

- **Download** sends you your current sheet as a file, a good starting point for edits.
- **Replace Sheet** uploads a new version. The bot shows a preview first, and your current Inspiration, injuries, and roll history stay as they are.
- **View Full Sheet** shows everything, including your secret items.
- **Roll Setups** lists your saved roll setups and removes the ones you don't need.

Imports and replacements post a short note in the channel, so the table knows when a sheet changes.

## Rolling

`/roll`, or Roll on your character panel, opens the roll panel. It has three short pages:

1. **Main page.** Pick a saved roll setup, like "Negotiate a deal," or pick an Attribute and a Skill. The Skill list also holds your Paths, for rolls on a Path connection. Note says what you're attempting.
2. **Bonuses.** The Bonuses list holds everything on your sheet with an Enhancement value, such as specialties, Edges, Gifts, gear, weapons, and contacts. Pick the ones that apply, and the bot adds them up. A Specialty only shows up on rolls of other Skills, since the rulebook has it help those and not its own Skill. The button says how many you have, like Bonuses (5), and how many are picked, like Bonuses 1 of 5, so they're hard to forget. The Facet list spends 1 Inspiration to add that Facet's rating as Enhancement. Enh − and + add any other Enhancement.
3. **Adjust.** Momentum, extra dice, Difficulty, Complication, and 10-again, 9-again, or 8-again. Leave Difficulty alone if you don't know it. Your injury penalty shows up here only when you're hurt.

The panel shows your pool as you click, such as "Manipulation + Persuasion: 7 dice, Enhancement +1, Difficulty 2." Press Roll from any page.

![The roll panel with Manipulation and Persuasion picked, showing 6 dice and Enhancement +2 from Skilled Liar](images/roll-panel.png)

**Plain dice.** For a roll that isn't built from your sheet, skip the Attribute and Skill, go to Adjust, and use Dice + to set the number of dice.

**Saved roll setups.** For a roll you make often, set up the Attribute, Skill, bonuses, and note, then press **Save Roll Setup** on the main page and give it a name. Next time, pick it from Saved roll setups at the top of the panel. It saves how the roll is set up, not its result: the dice are rolled fresh every time. Saving with an existing name replaces that setup. To remove one, open `/character` → Sheet → Roll Setups.

## What a Result Shows

![A roll result card: Competent success as the heading, the math under it, and 1 extra success to spend](images/roll-result.png)

```
🎲 Mara · Manipulation + Persuasion · 6 dice
"Bluffing past the bouncer"
Competent success
2 successes + 2 Enhancement = 4 vs Difficulty 3
• 1 extra success to spend, like on a Stunt to complicate, enhance, or defend
Dice: [10→7] [9] [7] [5] [3] [1]
Momentum 4/12
```

Above the result, an animation shows the dice tumbling and landing. Successes glow, 1s turn red, and Momentum dice are amber. A Momentum die that isn't a success turns gray but keeps an amber outline. Exploding dice go in waves once every die has landed: the dice that exploded burst together, the others move aside to make room, and the bonus dice drop in. Any bonus dice that explode go in the next wave.

| A plain roll | Exploding dice | Momentum dice |
| --- | --- | --- |
| ![Six dice tumble and land](images/dice-roll.gif) | ![Dice land, then the 10s burst and their bonus dice drop in](images/dice-explosions.gif) | ![The rolled dice land, then amber Momentum dice tumble in](images/dice-momentum.gif) |

When it's done, a die that exploded keeps a faint burst behind it, each bonus die has a small starburst, and a bracket joins each die to the bonus dice it set off. The SG can turn the animation off for the game. To watch it again, click the picture to open it full size.

The result comes first, as a heading, with the math under it and anything extra, like successes left to spend and what they can buy, as a short list. A rerolled 10 shows as 10→ and the new die. Nobody can edit or delete a posted roll. Each result also posts as one plain line of text, so session-recap bots that import the thread pick it up. In a practice session, both are labeled practice.

## Spending Momentum

The book says the table agrees before anyone spends Momentum. In play-by-post that vote can take a day, so the dice roll first and the vote settles which result counts.

1. Set Momentum on the roll panel's Adjust page and press Roll. You can spend up to half the pool.
2. All the dice roll at once. The Momentum dice show separately, marked pending, and the result shows the outcome with and without them.
3. The Momentum you spent is set aside so nobody else can spend it while the vote runs.
4. If the vote passes, the Momentum dice count. If it's rejected, they stop counting and the Momentum goes back in the pool. The picture still shows what they rolled, but crosshatched and dimmed.

![A roll waiting on a Momentum vote, showing the result with and without Momentum, and a separate vote post listing who has approved](images/momentum-vote.png)

![The same kind of roll after a rejected vote, with the Momentum dice crosshatched and dimmed next to the regular ones](images/dice-rejected.png)

If you didn't spend Momentum before rolling, the result has a Spend Momentum button that adds the extra dice the same way. For Skill Tricks and anything else that costs Momentum, press **Momentum** on your character panel. Pick a Skill Trick and the bot fills in the cost, or set an amount and give a reason, then press Start vote.

Each player in the session and the SG get Approve and Reject buttons, and the player spending counts as a yes. Any Reject stops the spend. An SG's approval or veto settles the vote right away. Anyone who hasn't voted after 24 hours counts as a yes, and the bot reminds them halfway through. Away players don't get a vote.

## Forgot a Bonus?

Press **Add Bonus** on the result. Pick from your sheet's bonuses, or press Other Bonus to name one and give its Enhancement. Enhancement never changes the dice, so adding it afterward gives the same result as picking it before rolling. The post updates, marks the bonus as added after the roll, and fixes any Momentum the result earned or lost. The SG can add a bonus to anyone's roll the same way.

## Rerolls

Some Edges let you reroll, such as Weak Spots. Press Reroll on your result and name the Edge. The bot rolls the pool again, keeps the original dice on the post crossed out, and notes which Edge you used. Each roll can be rerolled once.

## Inspiration and Gifts

On the **Inspiration** screen, the Gift list uses a Gift and takes its Inspiration cost, if it has one. A Gift that adds Enhancement also shows in the roll panel's Bonuses list. Gifts marked secret post without their name, and only the SG can see which one it was. **Spend** covers Dramatic Editing, Extraordinary Effort, Talented Defense, and anything else.

## Injuries

When you're hurt, the **Injuries** screen lets you pick which open box to fill, as the rules allow. The roll panel then offers your worst penalty as a Complication. Heal clears a box after rest or first aid. Taking an injury with no boxes left marks you Taken Out and adds 3 Momentum.

## Going Away

Under **More**, Going Away marks your character away, with an optional return date. Away characters can't roll and don't get a Momentum vote. The bot reminds the SG on the return date. Press I'm Back when you return.

## Commands

| Command | What it does |
| --- | --- |
| `/character` | Your home panel, or the way to import your first character |
| `/roll` | Opens the roll panel |
| `/help` | A short guide to the bot |
