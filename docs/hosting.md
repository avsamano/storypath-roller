# Installing and Hosting

Storypath Roller is self-hosted. Each group runs its own copy as one Docker container with one database file. It only connects out to Discord, so it needs no open ports.

## Requirements

- A machine that stays on and runs Docker, such as a NAS, a home server, or a small cloud server
- A Discord application with a bot token, from the [Discord Developer Portal](https://discord.com/developers/applications)
- Permission to add bots to your Discord server

The published image runs on both Intel/AMD and ARM machines.

## Create the Discord Bot

1. In the Discord Developer Portal, create an application and add a bot to it.
2. Copy the bot's token. Treat it like a password.
3. Invite the bot to your server with the `bot` and `applications.commands` scopes.

The bot works entirely through slash commands, buttons, and file uploads, so it needs no privileged intents.

## Run the Container

The image is `avsamano/storypath-roller` on Docker Hub. It's also on GitHub's registry as `ghcr.io/avsamano/storypath-roller`.

### With a Docker App or Dashboard

Most NAS systems and Docker dashboards let you search for an image and create a container from a form.

1. Search for `avsamano/storypath-roller` and download the `latest` tag.
2. Create a container from it with these settings:

| Setting | Value |
| --- | --- |
| Environment variable `DISCORD_TOKEN` | Your bot token. It's listed blank, ready to fill in |
| Environment variable `TZ` | Optional. Your time zone, like `America/New_York` |
| Folder or volume mapping | A folder on your machine, mapped to `/data` in the container |
| Restart policy | Always, or unless stopped |
| Ports | None needed |

3. Start the container and check its log for "Logged in as".

### With Docker Compose

1. Download [`docker-compose.yml`](../docker-compose.yml) and [`.env.example`](../.env.example) into a folder.
2. Rename `.env.example` to `.env` and put your token after `DISCORD_TOKEN=`.
3. Run `docker compose up -d`.

### With Docker on the Command Line

```
docker run -d --name storypath-roller --restart unless-stopped \
  -e DISCORD_TOKEN=your-token-here \
  -e TZ=America/New_York \
  -v /path/to/storypath-data:/data \
  avsamano/storypath-roller:latest
```

## Settings

| Variable | Needed | What it does |
| --- | --- | --- |
| `DISCORD_TOKEN` | Yes | The bot's token |
| `TZ` | No | Your time zone, like `America/New_York`, for log times and away-date reminders. Defaults to UTC |
| `DEV_GUILD_ID` | No | A server ID where commands appear right away. Without it, commands can take up to an hour to show up the first time |
| `PUID` / `PGID` | No | The user and group that own the data files. Defaults to 1000. Change them if the bot can't write to the data folder |
| `LOG_LEVEL` | No | `DEBUG`, `INFO`, `WARNING`, or `ERROR`. Defaults to `INFO` |
| `STORYPATH_DB` | No | Where the database lives inside the container. Defaults to `/data/storypath.db` |

The image lists `DISCORD_TOKEN`, `TZ`, `PUID`, and `PGID`, so Docker apps that read an image's settings show them when you create the container. Some apps add their own user and group variables too, under names like `UID` or `GROUP_ID`. The bot ignores those.

## Server Permissions

1. Give the bot View Channels, Send Messages, Send Messages in Threads, Embed Links, Attach Files, Read Message History, and Pin Messages in each campaign channel and its threads.
2. Make a private SG log channel that only the Storyguide and the bot can see.
3. Give the Storyguide Manage Threads in the campaign channel's own permissions, then have them run `/game setup` in the campaign channel.

One copy of the bot can run any number of campaigns in the same server, each in its own channel with its own SG. The bot also needs Manage Threads if the SG wants its Archive button to work.

## Updating

Pull the newest image and recreate the container, keeping the same `/data` folder. With Compose, that's `docker compose pull` and then `docker compose up -d`. Commands re-register by themselves.

`latest` always points at the newest release. To stay on one version, use its number as the tag instead, like `0.1.0`. To stay on a minor version and still get fixes, use a tag like `0.1`.

## Data and Backups

- The database is a single file, `storypath.db`, in the folder you mapped to `/data`. It holds every sheet, tracker, and roll history.
- Back up that file regularly. Copying it while the bot is stopped is safest.
- The container's log shows any errors. With Compose, run `docker compose logs -f`.

## Moving to a New Host

1. Stop the old bot and copy its database file.
2. Set up the container on the new machine with that file in its data folder. Use the same token, or a new application's token if someone else will own the bot.
3. With a new application, invite the new bot and remove the old one from the server.

Sheets, Momentum, and roll history all carry over in the database file. Players use the same commands as before.

## Building From Source

To run your own changes, clone the repository, change the `image:` line in `docker-compose.yml` to `build: .`, and run `docker compose up -d --build`.
