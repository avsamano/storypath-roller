# syntax=docker/dockerfile:1
# check=skip=SecretsUsedInArgOrEnv

# Builds the program from source. The release workflow builds it on a machine of each kind instead, which is much
# faster, and hands over its dist folder in place of this stage.
FROM rust:1.97.0-slim-trixie AS dist
ARG TARGETARCH
WORKDIR /src
COPY . .
RUN cargo build --locked --release \
 && mkdir -p "/${TARGETARCH}" \
 && cp target/release/storypath-roller "/${TARGETARCH}/"

FROM debian:trixie-slim
ARG TARGETARCH

RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /data

COPY --chmod=755 docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh
COPY --from=dist --chmod=755 /${TARGETARCH}/storypath-roller /usr/local/bin/storypath-roller
COPY LICENSE assets/fonts/LICENSE-DejaVu.txt /usr/share/doc/storypath-roller/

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
