#!/usr/bin/env bash
# Disposable CI services. Same owner/runtime split as the local Compose stack.
set -euo pipefail
export BINARY="$RUNNER_TEMP/api/burnout-server"
export ADMIN_URL=postgres://postgres:ci-owner@127.0.0.1/burnout
chmod +x "$BINARY"
out=artifacts/"$1"
shift
mkdir -p "$out"
psql "$ADMIN_URL" -v ON_ERROR_STOP=1 -f deploy/overlays/local/init.sql
DATABASE_URL="$ADMIN_URL" "$BINARY" migrate
LISTEN_ADDR=127.0.0.1:8081 "$BINARY" fake >"$out/fake.log" 2>&1 &
fake=$!
DATABASE_URL=postgres://burnout_app:local-app@127.0.0.1/burnout \
  LISTEN_ADDR=127.0.0.1:8080 OPENROUTER_BASE_URL=http://127.0.0.1:8081/ok \
  RESEND_BASE_URL=http://127.0.0.1:8081 RESEND_API_KEY=fake EMAIL_FROM=burnout@example.org \
  OPENROUTER_API_KEY=fake ESTIMATES_DAILY_LIMIT=1 "$BINARY" serve >"$out/server.log" 2>&1 &
server=$!
export API_PID=$server
trap 'kill "$fake" "$server" 2>/dev/null || true' EXIT
curl --max-time 3 --retry 15 --retry-delay 1 --retry-connrefused -fsS http://127.0.0.1:8080/readyz
kill -0 "$fake"
"$@"
