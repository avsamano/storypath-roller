# Rules the Bot Follows

The bot uses the Trinity Continuum Core Rulebook as written. Page numbers are the printed ones, so a Storyguide can check any ruling.

| Rule | What the bot does | Page |
| --- | --- | --- |
| Dice pool | Rolls d10s equal to Skill plus Attribute, or Path rating plus Attribute for Path connections | 69 |
| Target number | Counts each die at or above the character's target number as a success. Mundane, Talent, and Psion are 8. Proxy, Nova, and Aberrant are 7 | 70 |
| 10-again | Rerolls every 10 for a chance at more successes. 9-again and 8-again are options for abilities that grant them | 70 |
| Enhancement | Adds Enhancement as extra successes, but only when the dice rolled at least one success | 71 |
| Difficulty | Defaults to 1 when the SG sets none. Leftover successes after Difficulty and Complications set the degree of success | 72 |
| Degree of success | Labels leftover successes as Basic, Competent, Well Done, Amazing, or Sublime for 0 to 4+ | 72 |
| Stunts | Reminds you that extra successes can go to a Stunt that complicates, enhances, or defends. Which one is up to the table | 72 |
| Complications | Shows whether the roll had enough successes left to buy them all off | 72 |
| Opposed rolls | Uses the lower success count as the Difficulty for the higher one | 72 |
| Failure and botch | Adds 1 Momentum on a failure. A botch is zero successes with at least one 1, and adds 2 Momentum | 73 |
| Momentum pool | Starts each game at the number of active players, caps at three times that, and lets one spend use at most half the pool, rounded down | 73 |
| Momentum dice | Adds 1 die per Momentum spent, before or after the roll, in a single spend per roll | 73 |
| Specialties | Worth 1 Enhancement with 3 dots in the Skill, plus 1 for each dot above 3. A Specialty helps rolls of other Skills, never its own, so the Bonuses list leaves it out of rolls of its own Skill | 45 |
| Skill Tricks | Cost 1 Momentum unless the sheet says otherwise | 45 |
| Path contacts | Add the contact's dots as Enhancement when its tag fits. A contact starts at 1 dot, and the bot warns when one is worth more than its Path's rating | 40 |
| Injury Conditions | Bruised +1, Injured +2, Maimed +4 as a Complication. Only the worst one applies to a roll | 106 |
| Injury track | Bruised, Injured, Maimed, then Taken Out. Stamina 3 adds an Injured box and Stamina 5 adds a Bruised box | 106 |
| Taken Out | Adds 3 Momentum when a character is Taken Out | 107 |
| Initiative | Rolls the lower of Athletics + Cunning or Empathy + Dexterity. Ties go to the bigger pool | 101 |
| Facet actions | Spending 1 Inspiration adds Enhancement equal to the Facet's rating | 153 |
| Regaining Inspiration | Refills at the start of each session and returns 1 at each new scene | 154 |

## How Results Look

Each roll's card leads with the result, then the math, then anything extra as a short list.

![Four roll cards: a Competent success, a Failure, a Botch that adds 2 Momentum, and a hidden-Difficulty roll showing only its success count](images/results.png)

## Calls the Bot Makes

The book leaves room on a few points, so the bot handles them this way:

- **Games are sessions.** Each session started in a thread counts as one game for Momentum, sized by the players in that session's cast.
- **Votes don't hold up the dice.** Momentum dice roll right away and show as pending until the vote passes or fails. An SG's vote settles it at once, and silence counts as yes after 24 hours.
- **Consolation waits for the final result.** If you add Momentum to a failed roll, the Momentum its failure earned comes back out while the vote runs. A reroll works the same way, so a reroll that succeeds doesn't keep it.
- **Opposed rolls from a request.** The NPC's successes set the Difficulty, with a minimum of 1, and a tie goes to the player.
- **Bonuses can be added after the roll.** Enhancement adds to the successes and never changes the dice, so a forgotten bonus added afterward gives the same result as picking it first. The post marks it as added after the roll. If that turns a failure into a success, the failure's Consolation comes back out.
- **Opposed NPCs can have Enhancement too.** The SG can add it to the NPC's side after the roll. It counts only when the NPC rolled at least one success, the same as for players.
- **Rolls outside a session** use sheets but don't change Momentum or characters.
- **One Inspiration effect a turn is up to the table.** The book allows one effect with Inspiration each turn (p. 153). The bot charges for Facets and Gifts but doesn't stop a second effect in the same turn.
- **Complications are bought off together.** The book lets you spend on each Complication separately. The result shows whether there were enough successes for all of them, and the table decides which to buy when there aren't.

The bot currently covers Talents. Other tiers' powers and resources are on the [Roadmap](roadmap.md).
