# Installing and Hosting

Storypath Roller is self-hosted. Each group runs its own copy as one Docker container with one database file. It only connects out to Discord, so it needs no open ports.

## Requirements

- A machine that stays on and runs Docker, such as a NAS, a home server, or a small cloud server
- A Discord application with a bot token, from the [Discord Developer Portal](https://discord.com/developers/applications)
- Permission to add bots to your Discord server

The published image runs on both Intel/AMD and ARM machines.

## Create the Discord Bot

1. Open the [Discord Developer Portal](https://discord.com/developers/applications) and select **New Application**. Name it, for example "Storypath Roller". The name and icon are what players see.
2. On the **Installation** page:
   - Under **Installation Contexts**, uncheck **User Install** and keep **Guild Install**.
   - Set **Install Link** to **None**, then save.
3. On the **Bot** page:
   - Select **Reset Token** and copy the token. Discord shows it only once. Treat it like a password, and reset it here if it ever leaks.
   - Turn off **Public Bot**, so only you can add it to servers.
   - Leave all three **Privileged Gateway Intents** off. The bot works through slash commands, buttons, and file uploads, so it doesn't need them.
4. On the **OAuth2** page, under **OAuth2 URL Generator**:
   - Check the scopes `bot` and `applications.commands`.
   - Under **Bot Permissions**, check the permissions in the table below.
   - Set **Integration Type** to **Guild Install**, then copy the generated URL.
5. Open the URL, pick your server, and authorize. You need **Manage Server** on that server, so the server's admin may have to do this step.

| Permission | Used for |
| --- | --- |
| View Channels | Seeing the campaign channel and its threads |
| Send Messages | Posting rolls, votes, and sheet changes |
| Send Messages in Threads | Posting in session threads |
| Embed Links | Roll results and the Momentum tracker |
| Attach Files | The dice animation on rolls and initiative, sheet templates, and sheet downloads |
| Read Message History | Updating its own earlier posts |
| Pin Messages | Pinning the Momentum tracker in each session thread |
| Manage Threads | The **Archive thread** button when a session ends. Optional |

Instead of the generator, you can build the URL yourself. Replace `APP_ID` with the **Application ID** from the **General Information** page:

```
https://discord.com/oauth2/authorize?client_id=APP_ID&scope=bot+applications.commands&permissions=2252091871579136
```

If the campaign channel is private, add the bot to that channel's permissions after it joins. In a private thread, @mention the bot once so it's added to the thread.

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
  --log-opt max-size=10m --log-opt max-file=3 \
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
2. Give the Storyguide Manage Threads in the campaign channel's own permissions, then have them run `/sg` in the campaign channel and press Set Up Game.

One copy of the bot can run any number of campaigns in the same server, each in its own channel with its own SG. The bot also needs Manage Threads if the SG wants its Archive button to work.

## Updating

Pull the newest image and recreate the container, keeping the same `/data` folder. With Compose, that's `docker compose pull` and then `docker compose up -d`. Commands re-register by themselves.

`latest` always points at the newest release. To stay on one version, use its number as the tag instead, like `1.0.0`. To stay on a minor version and still get fixes, use a tag like `1.0`.

### From 0.4 to 1.0

Version 1.0 is a rewrite in another language. It has the same commands and settings, and it uses the same token and `/data` folder, so updating works the same way. Buttons on older posts keep working. Private panels that were open during the update don't, so run the command again.

Copy your data folder before you update. If something goes wrong, change the image tag to `0.4.5` and recreate the container. Version 0.4.5 can open a database that 1.0 has used, so you only need the copy if the database itself is damaged.

## Data and Backups

- The database is a single file, `storypath.db`, in the folder you mapped to `/data`. It holds every sheet, tracker, and roll history.
- Back up that file regularly. Copying it while the bot is stopped is safest.
- The container's log shows any errors. With Compose, run `docker compose logs -f`.

## Storage

| What's stored | Where | Limit |
| --- | --- | --- |
| Characters, sheets, sessions, rolls, votes, and roll requests | The database | None. This is your game's record, and it grows only when someone plays |
| The event log in `/sg` Settings | The database | The newest 1,000 entries per game |
| Momentum changes, kept for the Undo buttons | The database | The newest 500 per session |
| Saved points for undoing a session reset | The database | The newest 20 per session |
| The container's log | Docker | 30 MB with the Compose file or command above |

Docker keeps a container's log with no limit unless you set one. If you use a Docker app, look for its log options when you create the container, and set `max-size` to `10m` and `max-file` to `3`. The bot saves no other files. It makes dice pictures in memory and sends them straight to Discord.

## Moving to a New Host

1. Stop the old bot and copy its database file.
2. Set up the container on the new machine with that file in its data folder. Use the same token, or a new application's token if someone else will own the bot.
3. With a new application, invite the new bot and remove the old one from the server.

Sheets, Momentum, and roll history all carry over in the database file. Players use the same commands as before.

## Building From Source

To run your own changes, clone the repository, change the `image:` line in `docker-compose.yml` to `build: .`, and run `docker compose up -d --build`. Docker compiles the bot itself, so you don't need Rust installed. The first build takes several minutes.
