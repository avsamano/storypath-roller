import logging
import os
import sys
import time


def main() -> None:
    if hasattr(time, "tzset"):
        time.tzset()  # use TZ for log times and dates
    logging.basicConfig(
        level=os.environ.get("LOG_LEVEL", "INFO").upper(),
        format="%(asctime)s %(levelname)s %(name)s: %(message)s",
    )
    token = os.environ.get("DISCORD_TOKEN", "").strip()
    if not token:
        sys.exit("DISCORD_TOKEN isn't set. Copy .env.example to .env and add your bot token.")
    default_db = "/data/storypath.db" if os.path.isdir("/data") else "storypath.db"
    db_path = os.environ.get("STORYPATH_DB", "").strip() or default_db
    guild = os.environ.get("DEV_GUILD_ID", "").strip()

    from .bot import RollerBot

    bot = RollerBot(db_path, int(guild) if guild else None)
    bot.run(token, log_handler=None)


if __name__ == "__main__":
    main()
