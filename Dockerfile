# syntax=docker/dockerfile:1
# check=skip=SecretsUsedInArgOrEnv

# Build stage: install the bot and its libraries into Python's folder.
FROM python:3.12-slim-bookworm AS build
COPY pyproject.toml README.md /src/
COPY storypath_roller /src/storypath_roller
RUN pip install --no-cache-dir /src

# Final stage: plain Debian with that Python copied in. Starting from Debian rather
# than the Python image keeps the Python image's build variables out of the list
# that Docker dashboards show when you create a container.
FROM debian:bookworm-slim

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates netbase tzdata \
      libssl3 libsqlite3-0 libffi8 libbz2-1.0 liblzma5 zlib1g libexpat1 \
      libncursesw6 libreadline8 libuuid1 \
 && rm -rf /var/lib/apt/lists/*

COPY --from=build /usr/local /usr/local
RUN ldconfig && mkdir -p /data

COPY docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh
RUN chmod +x /usr/local/bin/docker-entrypoint.sh

LABEL org.opencontainers.image.title="Storypath Roller" \
      org.opencontainers.image.description="Discord dice bot for Trinity Continuum play-by-post games" \
      org.opencontainers.image.source="https://github.com/avsamano/storypath-roller" \
      org.opencontainers.image.licenses="AGPL-3.0-only"

# The settings a person fills in when creating the container.
ENV DISCORD_TOKEN="" \
    TZ="Etc/UTC" \
    PUID="1000" \
    PGID="1000"

VOLUME ["/data"]
ENTRYPOINT ["docker-entrypoint.sh"]
CMD ["storypath-roller"]
