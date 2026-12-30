# syntax=docker/dockerfile:1
# Caddy with the website inside. It also forwards the API to the server.
FROM node:24-alpine AS build
WORKDIR /work
COPY site/ site/
COPY docs/ docs/
COPY crates/core/src/library.rs crates/core/src/
COPY crates/ui/fonts/ crates/ui/fonts/
ARG SITE_URL=
RUN SITE_URL="$SITE_URL" node site/build.mjs

FROM caddy:2.10.2-alpine
RUN command -v getent || apk add --no-cache musl-utils
COPY --from=build /work/site/dist /srv
COPY deploy/Caddyfile /etc/caddy/Caddyfile
