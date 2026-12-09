FROM python:3.12-slim

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    STORYPATH_DB=/data/storypath.db

WORKDIR /app
COPY pyproject.toml README.md ./
COPY storypath_roller ./storypath_roller
RUN pip install --no-cache-dir .

RUN useradd --create-home --uid 1000 bot && mkdir -p /data && chown bot:bot /data
USER bot
VOLUME ["/data"]

CMD ["storypath-roller"]
