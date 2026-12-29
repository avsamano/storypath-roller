# syntax=docker/dockerfile:1
# check=skip=SecretsUsedInArgOrEnv

# The workflow builds the program first, on a machine of each kind, and puts it in dist/amd64 and dist/arm64.
FROM debian:trixie-slim
ARG TARGETARCH

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /data

COPY --chmod=755 docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh
COPY --chmod=755 dist/${TARGETARCH}/storypath-roller /usr/local/bin/storypath-roller
COPY LICENSE /usr/share/doc/storypath-roller/LICENSE
COPY storypath_roller/data/fonts/LICENSE-DejaVu.txt /usr/share/doc/storypath-roller/LICENSE-DejaVu.txt

LABEL org.opencontainers.image.title="Storypath Roller (Rust)" \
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
