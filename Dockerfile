FROM python:3.12-slim

LABEL org.opencontainers.image.title="Storypath Roller" \
      org.opencontainers.image.description="Discord dice bot for Trinity Continuum play-by-post games" \
      org.opencontainers.image.licenses="MIT"

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    STORYPATH_DB=/data/storypath.db \
    PUID=1000 \
    PGID=1000

WORKDIR /app
COPY pyproject.toml README.md ./
COPY storypath_roller ./storypath_roller
RUN pip install --no-cache-dir . && mkdir -p /data

COPY docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh
RUN chmod +x /usr/local/bin/docker-entrypoint.sh

VOLUME ["/data"]
ENTRYPOINT ["docker-entrypoint.sh"]
CMD ["storypath-roller"]
