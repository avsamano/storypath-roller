# Roster

Every character has a status, and only active characters vote on Momentum or count toward the pool's size. The bot never deletes a character, so roll history stays with them whatever happens.

```mermaid
stateDiagram-v2
    direction LR
    Away --> Active: back
    Active --> Away: away
    Active --> Retired: leaves
    Retired --> Active: returns
    Active --> NPC: SG takes over
    NPC --> Active: handed to a player
    Active --> Dead: character dies
```

A player can be away and come back, leave and return, or hand a character to the SG. Death is the only one-way change.

## Statuses

| Status | Rolls | Votes | Counts for Momentum | Typical reason |
| --- | --- | --- | --- | --- |
| Active | Yes | Yes | Yes | Playing normally |
| Away | No | No | No | Vacation, busy stretch, or a break |
| Retired | No | No | No | The player left the game |
| NPC | SG only | No | No | The character stays in the story without a player |
| Dead | No | No | No | The character died |

## How Counting Works

- Momentum counts players, not characters. A player with an active character counts once, however many characters they have.
- A new session starts its pool at the number of counted players in its cast. Two sessions running at once, such as a split party, each have their own pool.
- If someone goes away or comes back mid-session, the cap changes right away. The current pool isn't cut, but it can't grow past the new cap.
- Votes go to the counted players in that session's cast and the SG.

## Changing Status

![The SG's Players screen listing each character's status and owner](images/sg-players.png)


- Players mark themselves away and back from `/character` → More. They can add a return date, and the bot reminds the SG in the campaign channel that day.
- The SG changes any status from `/sg` → Players, and the bot posts each change in the channel.
- To replace a dead or retired character, the player imports a new sheet. The new character starts active, and the old one keeps its status and history.
- The SG can hand any character to a different player from `/sg` → Players, or make them an NPC. The character keeps its sheet, resources, and history.
