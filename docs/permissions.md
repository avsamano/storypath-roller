# Identity and Permissions

The bot knows people by their Discord account ID and reads each campaign channel's permissions to tell SGs from players. One person can be the SG in one channel and a player in another.

## Campaigns Are Channels

Each campaign lives in its own channel, and the bot keeps a separate game for each one. Session threads belong to their parent channel's game. A server can run as many campaigns as it has channels.

## Storyguides

- A person is a channel's SG when that channel's own permissions allow them Manage Threads, either directly or through a role.
- The bot only counts a grant set on the campaign channel itself. Server-wide permissions, including Administrator, don't count, so admins and moderators aren't SGs everywhere.
- A member-specific deny beats a role's allow, the same way Discord's own permissions work.
- A grant on a category makes the person SG of every synced channel in that category.
- A channel can have more than one SG. Any of them can use SG commands and approve or veto Momentum votes.
- Adding a co-SG or handing a game to someone new is a change to the channel's permissions. The bot needs no command for it.

## Players

- Anyone who can post in a campaign channel can import a character there. Owning a character makes you a player in that channel.
- For a private campaign, the channel's visibility settings decide who can join.

## Character Ownership

- A character belongs to the account that imported it. An SG can import for someone else with the owner option, as in `/sheet import owner: @Mara`.
- Ownership follows the account ID, so changing a username or nickname breaks nothing.
- The SG can move a character to a different owner with `/roster owner`. The character keeps its sheet, resources, and history.
- Characters an SG imports without naming an owner are NPCs. They don't count toward Momentum and don't vote.

## Who Can Do What

| Action | Player | SG |
| --- | --- | --- |
| Roll for a character | Their own | Any |
| Import or edit a sheet | Their own | Any, including NPCs |
| Press a roll request's Roll button | When it names their character | For NPCs only |
| Vote on Momentum | Yes, while active | Yes, and can approve or veto |
| Change Momentum or Inspiration directly | No | Yes |
| Change a status | Their own away and back | Any |
| Start and end sessions | No | Yes |
| See secret items and the SG log | Their own secret items | Everything |

## Setting Up a Campaign

1. In the campaign channel's settings, open Permissions, add the SG as a member or through a role, and allow Manage Threads.
2. The SG runs `/game setup` in the channel and picks the SG log channel.
3. Players import their characters with `/sheet import`.
