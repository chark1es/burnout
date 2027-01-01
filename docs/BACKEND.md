# Burnout server

## Deploy behind Kubeify’s reverse proxy

Use the Git repository as a Compose source and select [compose.kubeify.yaml](../compose.kubeify.yaml). The two services expose their container ports only. Kubeify handles public HTTPS. The standalone [compose.yaml](../compose.yaml) below owns its own host ports.

1. Keep PostgreSQL 17 and the migration job in the same private environment as the stack. Provision the restricted `burnout_app` login as described under [Production](#production). Run `burnout-server migrate` with the owner URL from the matching release before deploying the stack. Keep that URL on the migration job only.
2. Set `DATABASE_URL` to the runtime login’s connection string. Set `RESEND_API_KEY` and `EMAIL_FROM` for email codes. Store these as runtime secrets. The public hostname defaults to `burnout.spwnd.dev`. Set `DOMAIN` to another hostname without a scheme if needed for link previews.
3. For estimates, configure [provider privacy](#estimates-and-privacy) first. Add `OPENROUTER_API_KEY` to the API stack’s variables with **Secret** and **Runtime** enabled and **Build** disabled. Deploy the stack from the release that contains the journal. Check that `/v1/config` reports `estimates: true`. This confirms the service loaded a key. Test an estimate with a [granted account](#entitlements-and-billing) to verify provider access.
4. The web container resolves `kubeify-edge` on startup. If the ingress has a different name, set `BURNOUT_PROXY_CIDRS` to its IP or dedicated CIDRs, separated by spaces. Restart the web container if the edge address changes. Keep `TRUSTED_PROXIES=1`. Caddy reads `X-Forwarded-For` from the right, skips the ingress and [Cloudflare ranges](https://www.cloudflare.com/ips/), and passes one address to the API. Verify the ingress preserves the client address through Cloudflare. Avoid trusting a shared container network.
5. Route the hostname’s root path to the **web** service on HTTP port **8081**. Caddy serves the website and forwards API, update and health requests to `server:8080`. Leave both host ports unallocated.
6. Check `/readyz` and `/v1/config` through the public HTTPS hostname before building the mobile apps. An internal health check can pass while the reverse proxy still needs configuration.

For [automatic releases](RELEASING.md#automatic-server-releases), initialize the two deployment branches at their currently deployed commits before enabling auto-deploy. Connect the GitHub App to each resource with branch pushes and commit status reporting enabled. Keep the owner credential on the migration resource only.

| Kubeify resource | Branch | Configuration |
| --- | --- | --- |
| Burnout migrations (`migrate`) | `deploy/migrations` | Build the `migrations` target in `server/Dockerfile`. Set the pre-deploy command to `migrate`. Set the regular replica entrypoint to `/usr/bin/sleep` with argument `infinity`. |
| Burnout API (`server`) | `deploy/production` | Build `compose.kubeify.yaml` and keep the domain on `web`. |

The migration resource needs one portless replica because Kubeify skips pulling images for zero replicas. Its one-off hook uses the image’s original entrypoint and exits when migrations finish. Only the idle replica remains. Keep manual migration jobs disabled on a schedule.

## Run it on a server with Docker Compose

Use a Linux server with Docker Engine, Compose v2, BuildKit, Git, OpenSSL and about 3 GB of RAM or swap for the build. Point a DNS record such as `app.example.org` at the server. Open TCP 80 and 443 to the internet. If you publish an AAAA record, make sure IPv6 reaches this host too.

In Resend, add the sending domain, publish the DNS records it gives you and wait for verification. Create a key with **sending access only**, restricted to that domain. Choose a sender such as `Burnout <signin@example.org>`. Disable open and click tracking. The app needs no server for offline use.

From the repository root, create a private configuration and generate two different database passwords.

```sh
umask 077
cp .env.example .env
openssl rand -hex 24
openssl rand -hex 24
${EDITOR:-vi} .env
```

Set `DOMAIN` to the public hostname without a scheme. Put the two hex strings in `POSTGRES_PASSWORD` and `APP_PASSWORD`. Fill in `RESEND_API_KEY` and `EMAIL_FROM`. Keep `COMPOSE_PROFILES=https` for automatic HTTPS. Leave the optional keys empty unless you need the features below. Keep the file private and outside backups of source code. Both Git and the Docker build context exclude it. Avoid sharing `docker compose config` output because it includes secrets.

```sh
docker compose config --quiet
docker compose up -d --build
docker compose ps -a
host=$(sed -n 's/^DOMAIN=//p' .env)
curl -fsS --retry 10 --retry-all-errors --retry-delay 3 "https://$host/readyz"
curl -fsS "https://$host/v1/config"
```

Expect the one-shot `migrate` container to exit with status 0. Readiness returns an empty 200. Config should include `"sign_in":true`. Sign in once from the app to check live email delivery. Set the native build's `BURNOUT_API_URL` to this HTTPS origin. The server provides the [v1 API](../crates/api/src/lib.rs) and optional signed downloads. The same domain shows the [website](../README.md#website), including `/privacy/` and `/terms/`. Rebuild with `docker compose up -d --build` after changing it.

PostgreSQL 17 has no published port. On first initialization [the init script](../deploy/init.sql) creates the unprivileged `burnout_app` login. Only the migrator and administrative commands use the owner connection. The production project uses a separate database volume from both the old `burnout_pgdata` and the current development stack. Normal `docker compose down` keeps the data and certificates. **Never use `down -v` on this deployment.**

### Enable estimates and view logs

Set `OPENROUTER_API_KEY` and optionally `ESTIMATES_DAILY_LIMIT` in `.env`. Configure the [provider privacy settings](#estimates-and-privacy) first. Grant access after the person has signed in. To remove a grant later, run `docker compose run --rm migrate revoke person@example.org estimates`.

```sh
docker compose up -d
docker compose run --rm migrate grant person@example.org estimates --days 30
docker compose logs --tail=100 server migrate caddy
```

### Back up and restore

Run a daily owner dump. Choose a private directory outside the checkout, encrypt the archive and keep an off-host copy. Keep a separate secure copy of the configuration and record the release used.

```sh
umask 077
mkdir -p "$HOME/burnout-backups"
dump="$HOME/burnout-backups/$(date -u +%Y%m%dT%H%M%SZ).dump"
docker compose exec -T postgres pg_dump -U postgres -Fc burnout > "$dump" &&
  docker compose exec -T postgres pg_restore -l < "$dump" >/dev/null &&
  find "$HOME/burnout-backups" -name '*.dump' -mtime +28 -delete
```

The last line removes old backups once the new one is readable. **The [privacy policy](PRIVACY.md) promises that no backup is older than 30 days.** Apply the same limit to off-host copies and to snapshots your hosting company makes, or change the policy.

Practice restoring to an **empty volume on an isolated replacement host** with the matching release and a private `.env`. Keep the old server and volume intact. Copy the selected dump to `$HOME/burnout.dump`. Start only PostgreSQL so the login exists and the schema is empty. Restore as owner, preserve permissions and clear restored credentials and incomplete requests.

```sh
docker compose up -d --wait postgres
docker compose exec -T postgres pg_restore -U postgres -d burnout --no-owner \
  --exit-on-error --single-transaction < "$HOME/burnout.dump"
docker compose build server
docker compose run --rm migrate
docker compose run --rm migrate after-restore
```

**Run `after-restore` after every restore, before serving traffic. Skipping it can leave phones out of sync.** The command uses the owner login. In one transaction it changes the sync generation, signs everyone out, clears email challenges and releases unfinished estimate reservations. It preserves completed estimates. Even if later writes bring the revision back to a phone's old cursor, the new generation tells the phone to pull the full diary and resend missing records after sign-in. Ordinary restarts and updates keep the same generation.

Reapply account erasures and grant changes since the backup. Check the restored update version against the latest release before allowing publication. Stop writes to the old host for cutover. Start the replacement with `docker compose up -d --build`, verify readiness and account isolation, then direct traffic to it. When a device's cursor exceeds the restored revision, the server returns the lower cursor so the device can reconcile from a full pull.

### Update or roll back

Back up first. In a clean deployment checkout, record the current commit, fetch the release and substitute the intended tag for `vX.Y.Z`.

```sh
git rev-parse HEAD
git fetch --tags
git switch --detach vX.Y.Z
docker compose up -d --build
docker compose ps -a
docker compose logs --tail=50 migrate server
```

Repeat the readiness and config checks. For a compatible rollback, check out the recorded commit with `git switch --detach PREVIOUS_COMMIT`, restore the corresponding configuration and rerun `docker compose up -d --build`. This leaves newer migrations in place. The migrator and readiness check accept extra applied migrations and still reject changed checksums for known versions. Migration 0002 drops the old password column and is incompatible with the pre-deployment prototype. All later changes must support the previous release. If that condition fails, fix forward or recover from a verified backup before using the older image.

Changing a database password in `.env` alone does **not** change an existing login. Generate a new hex password, run `docker compose exec postgres psql -U postgres -d burnout` and enter `\password burnout_app` or `\password postgres` at the prompt. Update the matching value in `.env`, run `docker compose up -d` and check readiness. For provider keys, install the new value, recreate the service, verify delivery or estimates, then revoke the old key.

### Use another proxy or tunnel

If Caddy is running, stop it with `docker compose --profile https stop caddy`. Clear `COMPOSE_PROFILES=` in `.env`, keep the public hostname and run `docker compose up -d`. Forward HTTPS traffic to `127.0.0.1:8080` from a trusted host proxy. Preserve the original Host, allow 24 MiB bodies and at least 150 seconds for responses, and add HSTS. The API trusts one forwarding hop. **Overwrite X-Forwarded-For with the client IP** at the proxy. With a tunnel, accept the provider's client-IP header only over its authenticated path. Keep the API port private. Local processes with direct access can supply forwarding headers. The supplied [Caddyfile](../deploy/Caddyfile) uses the socket peer on the standalone HTTPS listener.

The website is part of the Caddy image. With your own proxy, build it with `node site/build.mjs` and serve `site/dist` for every path except `/v1/`, `/updates/`, `/healthz` and `/readyz`.

### Store review

Use a throwaway account containing only sample data. Set `REVIEW_EMAIL` and `REVIEW_CODE` together. Choose eight random digits including any leading zeros. Repeated patterns and ascending or descending sequences are rejected. Share the pair privately with reviewers. The fixed code replaces email for that address alone, including account deletion. Anyone with the pair can request a fresh challenge. **Clear both values and run `docker compose up -d` after review.** Existing challenges expire within ten minutes. Revoke review sessions or delete the throwaway account when finished.

### Host signed UI updates

Generate a separate upload token with `openssl rand -hex 32`. Set `OTA_UPLOAD_TOKEN` in `.env`, run `docker compose up -d` and configure the same value as the publisher's `BURNOUT_OTA_UPLOAD_TOKEN`. Use `https://app.example.org/updates/manifest.json` on your domain for `BURNOUT_OTA_URL`. Follow the [signing and store policy](OTA.md). Keep the signing key off the server. Unsetting the token disables both GET and PUT.

The publisher PUTs `/updates/bundle-X.Y.Z.zip` with a bearer token and `If-None-Match: *`, compares a public GET byte for byte and PUTs the manifest last. Every reused bundle name returns 412, even after pruning. The manifest must be JSON with an HTTPS `bundle_url` on the same host under `/updates/` naming an available ZIP. PostgreSQL atomically publishes the manifest and keeps the ten most recently uploaded ZIPs plus the current one. The phone verifies signatures and hashes. Downloads need no client header. The manifest revalidates on each read and bundles are immutable. Limits are 64 KiB for the manifest, 24 MiB for a ZIP and two simultaneous transfers per replica.

## Local development

The separate development project uses public credentials, loopback ports and a fake provider. Keep it off the network. Read the newest codes at [localhost:8081/emails](http://localhost:8081/emails) or filter by `?to=person@example.org`. It keeps the last 100 messages in memory.

```sh
docker compose -f compose.dev.yaml up --build
# In another terminal
curl -fsS http://127.0.0.1:8080/v1/config
docker compose -f compose.dev.yaml run --rm migrate grant person@example.org estimates --days 30
docker compose -f compose.dev.yaml down
```

To work on the API with Cargo, start only the dependencies and run the binary locally.

```sh
docker compose -f compose.dev.yaml up -d --build --wait postgres fake
docker compose -f compose.dev.yaml run --rm --build migrate
export DATABASE_URL=postgres://burnout_app:local-app@127.0.0.1/burnout
export LISTEN_ADDR=127.0.0.1:8080 METRICS_ADDR=127.0.0.1:9090
export OPENROUTER_BASE_URL=http://127.0.0.1:8081/ok OPENROUTER_API_KEY=fake
export RESEND_BASE_URL=http://127.0.0.1:8081 RESEND_API_KEY=fake EMAIL_FROM=signin@example.org
export OTA_UPLOAD_TOKEN=public-development-upload-token-only
cargo run --locked -p burnout-server -- serve
```

The binary reads environment variables directly. For development without the fake container, run `LISTEN_ADDR=127.0.0.1:8081 cargo run -p burnout-server -- fake` in another terminal. Choose the response by setting the final segment of `OPENROUTER_BASE_URL` to `ok`, `photo`, `unclear`, `malformed`, `slow`, `error`, `embedded`, `range`, `energy` or `extra`. For example, `http://127.0.0.1:8081/unclear` asks a question. Restart the API after a configuration change. The fake never calls OpenRouter.

## Environment

All server variables in the table also accept a file path via the suffix `_FILE`. Set either the direct value or the file variable. Supplying both is an error. Files must be UTF-8 and trailing whitespace is removed. Keep credentials in a secret manager and mount files read-only. Percent-encode URL credentials. Use a dedicated database and trusted HTTPS endpoints.

| Variable | Default | Purpose |
| --- | --- | --- |
| `DATABASE_URL` | required for DB commands | Secret PostgreSQL connection string. Use the runtime login for `serve` and a separate schema owner for `migrate`, `after-restore`, `grant` and `revoke`. Use `sslmode=verify-full` with a trusted CA in production. |
| `LISTEN_ADDR` | `0.0.0.0:8080` | HTTP bind IP and port for `serve`, `fake` and the local `healthcheck` target. Terminate TLS at the ingress. |
| `METRICS_ADDR` | unset | Optional second listener for private Prometheus `/metrics`. Provides request and server error totals. |
| `TRUSTED_PROXIES` | `0` | Number of trusted forwarding hops, 0–16. Zero uses the socket peer. Otherwise take the Nth address from the right of X-Forwarded-For and reject missing or invalid addresses. |
| `DB_POOL_SIZE` | `12` | Connections per serving replica, 1–100. Reserve additional connections for rollout surge, migrations and administration. |
| `RESEND_API_KEY` | unset | Secret sending key. Configure together with `EMAIL_FROM`. Omit both to disable email. |
| `EMAIL_FROM` | unset | A single verified sender such as `Burnout <signin@example.org>`. |
| `RESEND_BASE_URL` | `https://api.resend.com` | Base URL without `/emails`. HTTPS only except with the exact key `fake`. No redirects. |
| `REVIEW_EMAIL`, `REVIEW_CODE` | unset | Temporary [review access](#store-review). Both or neither. |
| `OTA_UPLOAD_TOKEN` | unset | Enables [UI hosting](#host-signed-ui-updates). At least 32 printable non-space ASCII characters. |
| `ADMIN_API_TOKEN` | unset | Enables the [admin API](#manage-access-from-discord). At least 32 printable non-space ASCII characters, different from `OTA_UPLOAD_TOKEN`. |
| `OPENROUTER_API_KEY` | unset | Server-only secret. Omit to disable estimates. The literal development value `fake` enables HTTP for the stand-in. |
| `OPENROUTER_BASE_URL` | `https://openrouter.ai/api/v1` | Base URL without `/chat/completions`. Redirects are disabled. |
| `OPENROUTER_MODEL` | `openai/gpt-6-luna` | Model supporting vision, strict structured output and the required privacy controls. |
| `OPENROUTER_TIMEOUT_S` | `20` | 1–60 seconds per provider attempt. Total HTTP deadline is twice this value plus 20 seconds. Keep this below client and ingress deadlines. |
| `ESTIMATES_DAILY_LIMIT` | `20` | 1–10000 successful responses per account per UTC day, for every account without [its own limit](#manage-access-from-discord). Keep equal across replicas. |

`TEST_ADMIN_URL` and `TEST_DATABASE_URL` belong only to the CI integration harness. They point at a disposable database and its owner and runtime logins. Neither is used by the server binary.

## Protocol and security

* The optional integer `X-Burnout-Version` header identifies the client API revision. Revisions below the minimum in `/v1/config` receive HTTP 426.
* Browser requests send `X-Burnout-Client: web`. Session cookies use `__Host-burnout`, Path=/, HttpOnly, Secure and SameSite=Strict. Keep the browser and API on one origin. No cross-origin access or preflight approval is provided. Use a local HTTPS proxy for browser development.
* Native code requests and verification send `X-Burnout-Client: app` to obtain the token. The host sends `Authorization: Bearer <token>` on subsequent requests. Tokens contain 256 random bits. Only SHA-256 digests are persisted. Sessions expire after 30 idle days or 180 days from issue, whichever comes first.
* `POST /v1/auth/code` accepts `email`, trims it and lowercases the ASCII mailbox. Known and new addresses receive the same answer with a random 256-bit `challenge`, `expires_in_s: 600` and a suggested `resend_in_s: 30`. The server waits up to ten seconds for Resend. An unavailable or unconfigured mail service returns HTTP 503 `email_unavailable`. Config reports `sign_in` when mail is configured.
* `POST /v1/auth/verify` takes `challenge`, `code` and `device`. The first successful verification creates the account. For deletion, request `POST /v1/me/delete-code` while signed in, then submit that challenge and code to `DELETE /v1/me`. Only a deletion challenge for that account works. A new request leaves earlier challenges valid. A successful verification invalidates all outstanding challenges for that address across both purposes.
* `POST /v1/me/name` takes `first` and `last`, trims and collapses spaces, and returns the updated user. The first name is required and the last name can be empty. Each allows 50 characters. New accounts report empty names until someone gives one, which is how the app knows to ask after sign-in.
* The device keeps the challenge. PostgreSQL stores its SHA-256 digest and a separate domain-separated SHA-256 digest of the challenge and code together. A database reader lacks the challenge needed to check guesses offline. The server commits each attempt before comparison, strips spaces and hyphens, requires eight ASCII digits and compares digests in constant time. Wrong, expired, used and exhausted codes all return HTTP 422 `invalid_code`.
* Five attempts against a uniform eight-digit code give at most 5 in 100 million odds (1 in 20 million). Sends across replicas are limited to 5 per address per 15 minutes, 10 per address per hour and 20 per IP per hour. Ten challenges allow at most 50 guesses, or 1 in 2 million per address per hourly bucket. At a sustained 240 challenges per day the upper bound is 1 in about 83,333 per address per day. These are fixed windows, so a short period crossing a boundary can include requests from both buckets. The estimates assume fresh random codes and exclude fixed review credentials.
* PostgreSQL groups IPv6 by /64 and counts IPv4 individually. IP limits also include 1200 API requests per minute, 100 authentication or deletion requests per 15 minutes and 120 update requests per minute. Accounts get 600 authenticated calls per minute, 30 estimate attempts per minute and 10 deletion attempts per 15 minutes. HTTP 429 includes retry guidance.
* Only use a positive trusted proxy count when ingress controls prevent direct access and each trusted hop appends or sanitizes the forwarding chain. The production overlay assumes one hop and a NetworkPolicy-enforcing CNI. Configure connection, request-size and rate controls at the edge as well.
* The runtime account must be a member of `burnout_app` or that role itself, with no role administration, superuser, BYPASSRLS or owner membership. Startup rejects an unsafe role. Pre-authentication identity lookups and expired-row cleanup use narrowly scoped owner functions. Account queries use explicit user keys and a transaction-local PostgreSQL setting checked by row-level policies. The runtime login cannot write grants or limits directly. It can call owner functions that list accounts, change the `admin` grant and set a daily limit, so treat its credentials as able to do so. RLS protects against missing predicates. Protect database credentials independently because the service selects the transaction identity.
* POST sync accepts up to 500 changes and 8 MiB, with a 512 KiB limit per canonical record. Other JSON requests allow 16 KiB except estimates, which allow 3 MiB. Use explicit `data: null` to delete. Core validates and canonicalizes records before storage. Settings are shared without device-only fields. A per-user row lock serializes revision assignment through commit. Identical replays succeed without advancing the revision. Stale writes to existing keys return the current record. A key missing after a restore accepts an insert even if the client remembers a prior revision. Each pull page includes the database generation UUID. A changed generation invalidates old revisions even when the cursor is unchanged. Only advance the read cursor from a successfully applied pull page. Pull requests default to 100 rows and allow 1–500. A byte cap can shorten a page. Keep pulling while `more` is true. A `since` above the current revision yields an empty page with that lower cursor and `more: false`. Reconcile with a full pull before resuming incremental sync. Tombstones remain until account deletion.
* The server counts live records under the same account lock. It allows 5,000 exercises, 2,000 animations, 100,000 foods, one settings record and 49,999 completed workouts, leaving one workout slot for an active session. The combined limit is 18 MiB of uncompressed PostgreSQL JSON text. The remaining 2 MiB of the diary file budget allows for file structure, device settings and local data. A change that exceeds a limit gets an account-full rejection without consuming a revision. Other valid changes in the batch still apply in order. Deletions and smaller replacements free space even if the account already exceeds a limit.

## Estimates and privacy

The server checks a live grant and reserves quota in a short transaction before image processing or inference. The provider request runs outside that transaction. Both successful estimates and clarifying questions count. Failures release their reservation. Unfinished reservations expire after three minutes. The provider may still bill failed attempts.

Photos must be JPEG, PNG or WebP data URLs of at most 2 MiB decoded, 8192 pixels on either side and 16 million pixels total. The server checks the format, decodes, applies orientation, flattens transparency and creates a fresh JPEG at up to 1280 pixels on the long edge. Metadata is discarded. Visible identifying details can still be in the photo. Only the submitted text, detail, locale, re-encoded image and, with permission, a location in hundredths of a degree are sent as user input. The location is never logged or stored. No account identifier or saved history is supplied. Treat the result as an estimate. The model can misidentify foods and portion sizes.

With device consent, the journal sends text and details after 850 ms of inactivity, or 1.6 seconds while the keyboard is composing a word. Enter submits immediately. Photos require explicit submission. A correction replaces the saved line on success. Each successful request can use quota, even when later typing supersedes it. Clients that omit `web_search` or set it to false have no search tool.

GPT-6 Luna uses low reasoning effort. The server restricts Luna to Azure, currently listed with `safety_retention: false` in the [ZDR endpoint catalog](https://openrouter.ai/api/v1/endpoints/zdr). Keep **ZDR only** enabled in OpenRouter even when using this route. Verify the catalog again before changing the provider or model. With `web_search: true`, the model may use [Parallel through OpenRouter](https://openrouter.ai/docs/guides/features/server-tools/web-search) once per attempt for branded, restaurant or unfamiliar foods. It gets up to three results with low context, using turbo for English and Japanese and basic for other locales. The prompt limits queries to public food terms. [Model routing controls](https://openrouter.ai/docs/guides/features/zdr) do not cover search query retention.

The [OpenRouter schema](https://openrouter.ai/docs/guides/features/structured-outputs) is strict. The server independently checks every returned field, nutrient bounds and energy consistency, recomputes totals and retries malformed output once. Energy checks include ethanol at 7 kcal/g and allow for lower energy from fiber. The ethanol field stays on the server. An energy mismatch alone lowers confidence to `low` so the estimate remains editable. [Image inputs](https://openrouter.ai/docs/guides/overview/multimodal/image-understanding) are inline. [Provider routing](https://openrouter.ai/docs/guides/routing/provider-selection) requires supported parameters, denies data collection and requests zero retention. **Also set the provider account to ZDR only, exclude safety retention and disable prompt logging.** Per-request ZDR can permit safety retention depending on account settings. Do not relax these controls to fix missing model routes. [Provider errors](https://openrouter.ai/docs/api_reference/errors-and-debugging) including those inside HTTP 200 responses are converted to generic unavailable or timeout errors. Nothing from an upstream error body is passed on.

The database stores normalized email, creation time, session and challenge digests, code digests and attempt counts, expirations, sync revisions, record JSON and tombstones, grants and billing event references. Saved workouts, notes, food records and nutrition can disclose health information. A saved and synced food entry includes its name and detail. Raw estimate prompts and images are never persisted by the service. Daily usage records contain random request IDs and dates. Rate buckets contain hashed subjects including addresses, which may still be linkable. Cleanup runs on startup and every 15 minutes and removes expired rows and usage older than yesterday.

API logs include random request ID, route template, status and elapsed time. Do not enable body, header, query parameter or database bind-value logging at proxies, observability agents or PostgreSQL. Protect CLI invocations because account email is a command argument. Resend receives the address and message. Delivery failures log only the upstream status when available. Account deletion cascades across live account data and removes account-specific buckets. Independent IP counters expire normally. Existing backups and upstream processors have their own retention periods. Encrypt data and backups, restrict operator access and enforce a documented retention and erasure policy.

## Entitlements and billing

Use the administrative credential in a restricted operator environment. A timed grant extends access through at least N days from now. It preserves a later existing expiry or permanent access. Omitting days makes the admin grant permanent. Revoking removes only the admin source.

```sh
export DATABASE_URL_FILE=/run/secrets/owner-url
burnout-server grant person@example.org estimates --days 30
burnout-server grant person@example.org estimates
burnout-server revoke person@example.org estimates
```

### Manage access from Discord

The [Discord bot](https://github.com/chark1es/spwnd-discord-bot) manages the same admin grant with `/burnout`, and can give one account its own daily limit. Generate a token with `openssl rand -hex 32`, set it as `ADMIN_API_TOKEN` here and as `BURNOUT_ADMIN_TOKEN` on the bot, and set the bot's `BURNOUT_API_URL` to this origin. Without the token the endpoints do not exist. Anyone with it can read every account's name and email address and change access, so keep it in a secret store.

All endpoints are `POST` with JSON and `Authorization: Bearer <token>`. Each address gets 300 requests per minute.

| Path under `/v1/admin/users` | Body |
|---|---|
| `/search` | `{ search, limit? }`. Part of a name or email, or an account ID. Up to 25 accounts. |
| `/get` | `{ id }` |
| `/pro` | `{ id, mode: "timed", amount, unit }` replaces the admin grant starting now, for up to 10 years. Units run from `minutes` to `years`. `mode` can also be `lifetime` or `clear`. |
| `/extend` | `{ id, days }` or `{ all: true, days }`. Adds to active timed grants only. |
| `/limit` | `{ id, limit }`, 1–10000. Omit `limit` to return to `ESTIMATES_DAILY_LIMIT`. |

A limit does not give access by itself and stays in place until it is changed. There is no record of who made a change beyond the bot's own log.

### Payments

There is no payment integration. To add one, give a separate billing worker access to the entitlement tables and a verified customer-to-user mapping. Verify the provider signature, resolve the internal UUID, reconcile event order against the current subscription, then call [entitlements::apply](../server/src/entitlements.rs) with a stable source and a unique provider event reference. Use `Grant` for an authoritative replacement, `Extend` for a later absolute expiry and `Revoke` for removal. The event receipt and change commit together. Repeated source/reference pairs are ignored. Expired rows are excluded on every check. Any remaining active source still grants access.

## Kubernetes

### Local cluster

A kind cluster with a default storage class can run the complete fake-backed stack. The local overlay includes public test credentials, one PostgreSQL StatefulSet with a PVC and a fake provider. Use only an isolated namespace or disposable cluster.

```sh
docker build -f server/Dockerfile -t burnout-server:local .
kind create cluster --name burnout
kind load docker-image burnout-server:local --name burnout
kubectl apply -k deploy/overlays/local
kubectl rollout status statefulset/postgres --timeout=240s
kubectl rollout status deployment/burnout --timeout=240s
kubectl port-forward service/burnout 8080:80
```

The [server workflow](../.github/workflows/server.yml) runs integration tests with PostgreSQL 17 and builds the image. Its kind job uses [smoke.py](../deploy/smoke.py) to exercise two accounts, a sync round trip, the access gate, a CLI grant, fake inference, persistence across a rolling restart and generation changes after restore. Metrics-based scaling needs metrics-server. A kind cluster without it can still run at the configured replica count.

### Production

1. Provision a dedicated backed-up PostgreSQL 17 database and owner with permission to manage the public schema. In that database have the DBA create `burnout_app` using `CREATE ROLE burnout_app LOGIN NOSUPERUSER NOCREATEROLE NOBYPASSRLS`, then set its password using the database secret manager or the interactive psql command `\password burnout_app`. Keep the owner and runtime identities separate. Require verified TLS and restrict connections to the cluster and administration network.
2. Build and publish the image to your private registry. Set the immutable release tag or digest in [production kustomization](../deploy/overlays/production/kustomization.yaml). Configure registry pull access. Set the HTTPS host and ingress class in [ingress.yaml](../deploy/overlays/production/ingress.yaml). Route the UI on the same origin. The sample ingress expects nginx-compatible settings, routes for `/v1` and `/updates`, a 24 MiB body limit and at least 150 seconds of upstream read time.
3. Install the ingress controller, metrics-server and a CNI that enforces NetworkPolicy. Adjust [network.yaml](../deploy/base/network.yaml) for the ingress and monitoring namespaces, DNS, DB and HTTPS ports. Restrict egress further to your DB and approved HTTPS destinations including Resend with your network firewall. Adjust the [ConfigMap generator](../deploy/base/kustomization.yaml) for forwarding hops, model, quota and pool size. Size the DB for up to eight replicas plus surge.
4. Create the namespace and supply `burnout-runtime`, `burnout-migrator` and the ingress TLS certificate from your secret manager. The [Secret example](../deploy/overlays/production/secrets.example.yaml) is excluded from the overlay. The migrator needs only the owner's `DATABASE_URL`. The runtime Secret uses its own URL, Resend credentials and optional estimate, review and update settings. Limit access to Secret reads, pod creation, debugging and exec. Do not put secrets in image layers, manifests in Git or command history.
5. Review rendered manifests, deploy and verify readiness. For example, with secrets mounted as files on a trusted administrative machine, a deployment with sign-in enabled uses

```sh
kubectl create namespace burnout
kubectl -n burnout create secret generic burnout-runtime --from-file=DATABASE_URL=/run/secrets/runtime-url \
  --from-file=RESEND_API_KEY=/run/secrets/resend-key --from-file=EMAIL_FROM=/run/secrets/email-from
kubectl -n burnout create secret generic burnout-migrator --from-file=DATABASE_URL=/run/secrets/owner-url
kubectl -n burnout create secret tls burnout-tls --cert=/run/secrets/tls.crt --key=/run/secrets/tls.key
kubectl kustomize deploy/overlays/production
kubectl -n burnout apply -k deploy/overlays/production
kubectl -n burnout rollout status deployment/burnout --timeout=300s
kubectl -n burnout get pods,hpa,pdb,ingress
kubectl -n burnout port-forward service/burnout 8080:80
# From another terminal
curl -fsS http://127.0.0.1:8080/readyz
```

When using `--from-file` to create Secret values for environment variables, use files without a trailing newline. Supply extra `--from-file` arguments for optional variables. To use the binary's `*_FILE` support instead, mount the Secret as a volume and set path variables in the pod.

Each pod first runs `migrate` as an init container. SQLx uses a PostgreSQL advisory lock and validates checksums. Migrations are embedded and forward only. Never edit an applied migration. Use a new numbered file, keep changes compatible with old replicas and perform lengthy backfills separately. For an incompatible release, stage schema expansion, application rollout and later cleanup. For a compatible rollback, run `kubectl -n burnout rollout undo deployment/burnout` and `kubectl -n burnout rollout status deployment/burnout`. Keep the previous ConfigMap and Secrets available and restore the previous overlay in your deployment system. The old init container ignores extra applied migrations while checking all its own checksums. See [rollback limits](#update-or-roll-back).

`/healthz` checks process liveness and `/readyz` checks DB access and every embedded checksum. The metrics port is separate from the public Service. Monitor 5xx rates, readiness, pool pressure, database storage and email delivery failures. SIGTERM stops accepting new connections and drains active requests.

## Backups, restore and rotation

* Enable encrypted managed snapshots and point-in-time recovery with separate access controls. For a logical backup, use the **owner** with a protected libpq service and password file. For example, `PGSERVICE=burnout-owner pg_dump --format=custom --file=/secure/burnout.dump`. Store the encrypted archive off-cluster. Back up role definitions and secret-manager configuration separately. A runtime-role dump may miss rows or fail under RLS.
* Restore into an isolated, empty database with owner and runtime roles provisioned. Preserve ACLs and confirm ownership of security-definer functions. For example, run the following from a trusted administration environment with the release binary and owner credentials pointing at the replacement database.

```sh
PGSERVICE=burnout-restore pg_restore --exit-on-error --single-transaction --no-owner \
  --dbname=burnout_restore /secure/burnout.dump
export DATABASE_URL_FILE=/run/secrets/restore-owner-url
burnout-server migrate
burnout-server after-restore
```

**Run `after-restore` before opening traffic on every restored database, including snapshot and point-in-time recoveries. Skipping it can leave phones out of sync.** This rotates the generation, invalidates restored sessions and codes and removes pending estimate reservations. Reapply erasures and billing changes since the snapshot. Verify row counts, readiness and isolation with separate roles. Pause writes during cutover and keep the old database read-only until verification.

* For mail or OpenRouter, issue replacement credentials, update the runtime Secret, run `kubectl -n burnout rollout restart deployment/burnout`, wait for rollout success, verify the feature and revoke the old credentials. Rotate the DB login using a second unprivileged login inheriting `burnout_app` during the rollout. Drain old connections before disabling the previous login. Rotate the owner password separately and update the migrator Secret before another rollout. Keep the schema owner identity stable. Rotate the TLS Secret through the ingress controller. There is no signing secret for sessions. To invalidate all sessions after a compromise, delete the session and challenge rows in an owner transaction.
