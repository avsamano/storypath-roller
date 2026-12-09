import logging
import os
import sys


def main() -> None:
    logging.basicConfig(
        level=os.environ.get("LOG_LEVEL", "INFO").upper(),
        format="%(asctime)s %(levelname)s %(name)s: %(message)s",
    )
    token = os.environ.get("DISCORD_TOKEN", "").strip()
    if not token:
        sys.exit("DISCORD_TOKEN isn't set. Copy .env.example to .env and add your bot token.")
    db_path = os.environ.get("STORYPATH_DB", "storypath.db")
    guild = os.environ.get("DEV_GUILD_ID", "").strip()

    from .bot import RollerBot

    bot = RollerBot(db_path, int(guild) if guild else None)
    bot.run(token, log_handler=None)


if __name__ == "__main__":
    main()
