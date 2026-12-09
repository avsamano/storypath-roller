# Installing and Hosting

Storypath Roller is self-hosted. Each group runs its own copy as one Docker container with one database file. It only connects out to Discord, so it needs no open ports.

## Requirements

- A machine that stays on, with Docker and Docker Compose
- A Discord application with a bot token, from the [Discord Developer Portal](https://discord.com/developers/applications)
- Permission to add bots to your Discord server

## Setting Up

1. Create an application in the Discord Developer Portal, add a bot to it, and copy its token.
2. Copy `.env.example` to `.env` and put the token after `DISCORD_TOKEN=`.
3. Start the container with `docker compose up -d --build`.
4. Invite the bot with the `bot` and `applications.commands` scopes.

Commands can take up to an hour to show up in a server the first time. While testing, put your server's ID after `DEV_GUILD_ID=` in `.env`, and they appear right away.

The bot works entirely through slash commands, buttons, and file uploads, so it needs no privileged intents.

## Server Permissions

1. Give the bot View Channels, Send Messages, Send Messages in Threads, Embed Links, Attach Files, Read Message History, and Pin Messages in each campaign channel and its threads.
2. Make a private SG log channel that only the Storyguide and the bot can see.
3. Give the Storyguide Manage Threads in the campaign channel's own permissions, then have them run `/game setup` in the campaign channel.

One copy of the bot can run any number of campaigns in the same server, each in its own channel with its own SG. The bot needs Manage Threads too if the SG wants its Archive button to work.

## Data and Backups

- The database is a single file, `data/storypath.db` with the default compose file. It holds every sheet, tracker, and roll history.
- Back up that file regularly. Copying it while the bot is stopped is safest.
- To update, pull the new code and run `docker compose up -d --build` again. Commands re-register by themselves.
- `docker compose logs -f` shows the bot's log, including any errors.

## Moving to a New Host

1. Stop the old bot and copy its database file.
2. Set up the container on the new machine with that file. Use the same token, or a new application's token if someone else will own the bot.
3. With a new application, invite the new bot and remove the old one from the server.

Sheets, Momentum, and roll history all carry over in the database file. Players use the same commands as before.
