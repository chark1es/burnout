# Burnout server

The Rust binary serves the [v1 contract](REDESIGN.md) on PostgreSQL 17. Offline use needs no server. The browser uses the same HTTPS origin as the API. The native host takes its origin from the build-time `BURNOUT_API_URL` and stores its bearer token in the platform credential store.

## Local development

From the repository root with Docker Compose v2 and BuildKit, run

```sh
docker compose up --build
```

Compose binds PostgreSQL, the API and the fake provider to loopback. It creates the runtime login on **first database initialization**, applies the embedded migrations with a separate owner and starts the service with the fake provider. The local passwords are public development values. Never expose this stack to the network. The service has no UI assets.

```sh
curl -fsS http://127.0.0.1:8080/readyz
curl -fsS http://127.0.0.1:8080/v1/config
# After registering through the app
docker compose run --rm migrate grant person@example.org estimates --days 30
docker compose run --rm migrate revoke person@example.org estimates
docker compose down
```

The named database volume survives `down`. To work on the API with Cargo, start only the dependencies and run the real binary from this checkout.

```sh
docker compose up -d --build --wait postgres fake
docker compose run --rm --build migrate
cp -n .env.example .env
set -a
. ./.env
set +a
cargo run --locked -p burnout-server -- serve
```

The binary accepts environment variables directly. It does not read dotenv files. For development without the fake container, run `LISTEN_ADDR=127.0.0.1:8081 cargo run -p burnout-server -- fake-openrouter` in another terminal. Choose the response by setting the final segment of `OPENROUTER_BASE_URL` to `ok`, `photo`, `unclear`, `malformed`, `slow`, `error`, `embedded`, `range`, `energy` or `extra`. For example, `http://127.0.0.1:8081/unclear` asks a question. Restart the API after a configuration change. The fake never calls OpenRouter.

## Environment

All variables also accept a file path via the suffix `_FILE`. Set either the direct value or the file variable. Supplying both is an error. Files must be UTF-8 and trailing whitespace is removed. Keep credentials in a secret manager and mount files read-only. Percent-encode URL credentials. Use a dedicated database and trusted HTTPS endpoints.

| Variable | Default | Purpose |
| --- | --- | --- |
| `DATABASE_URL` | required for DB commands | Secret PostgreSQL connection string. Use the runtime login for `serve` and a separate schema owner for `migrate`, `grant` and `revoke`. Use `sslmode=verify-full` with a trusted CA in production. |
| `LISTEN_ADDR` | `0.0.0.0:8080` | HTTP bind IP and port for `serve`, `fake-openrouter` and the local `healthcheck` target. Terminate TLS at the ingress. |
| `METRICS_ADDR` | unset | Optional second listener for private Prometheus `/metrics`. Provides request and server error totals. |
| `TRUSTED_PROXIES` | `0` | Number of trusted forwarding hops, 0–16. Zero uses the socket peer. Otherwise take the Nth address from the right of X-Forwarded-For and reject missing or invalid addresses. |
| `DB_POOL_SIZE` | `12` | Connections per serving replica, 1–100. Reserve additional connections for rollout surge, migrations and administration. |
| `SMTP_URL` | unset | Secret implicit TLS SMTP URL such as `smtps://user:password@smtp.example.invalid:465`. |
| `SMTP_FROM` | unset | Verified sender mailbox. Configure with `SMTP_URL` or omit both to disable reset. |
| `OPENROUTER_API_KEY` | unset | Server-only secret. Omit to disable estimates. The literal development value `fake` enables HTTP for the stand-in. |
| `OPENROUTER_BASE_URL` | `https://openrouter.ai/api/v1` | Base URL without `/chat/completions`. Redirects are disabled. |
| `OPENROUTER_MODEL` | `openai/gpt-4.1-mini` | Model supporting vision, strict structured output and the required privacy controls. |
| `OPENROUTER_TIMEOUT_S` | `20` | 1–60 seconds per provider attempt. Total HTTP deadline is twice this value plus 20 seconds. Keep this below client and ingress deadlines. |
| `ESTIMATES_DAILY_LIMIT` | `20` | 1–10000 successful responses per account per UTC day. Keep equal across replicas. |

`TEST_ADMIN_URL` and `TEST_DATABASE_URL` belong only to the CI integration harness. They point at a disposable database and its owner and runtime logins. Neither is used by the server binary.

## Protocol and security

* The optional integer `X-Burnout-Version` header identifies the client API revision. Revisions below the minimum in `/v1/config` receive HTTP 426.
* Browser requests send `X-Burnout-Client: web`. Session cookies use `__Host-burnout`, Path=/, HttpOnly, Secure and SameSite=Strict. Keep the browser and API on one origin. No cross-origin access or preflight approval is provided. Use a local HTTPS proxy for browser development.
* Native registration and login send `X-Burnout-Client: app` to obtain the token. The host sends `Authorization: Bearer <token>` on subsequent requests. Tokens contain 256 random bits. Only SHA-256 digests are persisted. Sessions expire after 30 idle days or 180 days from issue, whichever comes first.
* Email normalization trims whitespace and lowercases an ASCII mailbox. Passwords must have at least 10 characters after trimming and at most 256 bytes. Common passwords and repeated characters are rejected. Argon2id uses 32 MiB, three passes, one lane and per-password salts. Hashing and image work share a bounded blocking pool. Missing accounts incur the same verification work as an incorrect password.
* With SMTP enabled, reset requests return 202 for a valid email regardless of membership. Delivery is asynchronous and best effort. A new request replaces the previous code. Codes expire in 15 minutes, are stored as digests and are consumed once. Reset signs out all sessions. Authenticated password changes keep only the current session. Without SMTP the config flag is false and reset returns 503.
* PostgreSQL counts attempts across replicas. The IP limits are 1200 requests per minute and 100 authentication or deletion requests per 15 minutes. Each address used for sign-in or registration has 15 attempts per 15 minutes. Reset request and confirmation limits are 3 and 8 per 15 minutes. Accounts get 600 authenticated calls per minute, 30 estimate attempts per minute and 10 password-change or deletion attempts per 15 minutes. A 429 response includes retry guidance.
* Only use a positive trusted proxy count when ingress controls prevent direct access and each trusted hop appends or sanitizes the forwarding chain. The production overlay assumes one hop and a NetworkPolicy-enforcing CNI. Configure connection, request-size and rate controls at the edge as well.
* The runtime account must be a member of `burnout_app` or that role itself, with no role administration, superuser, BYPASSRLS or owner membership. Startup rejects an unsafe role. Pre-authentication identity lookups and expired-row cleanup use narrowly scoped owner functions. Account queries use explicit user keys and a transaction-local PostgreSQL setting checked by row-level policies. The runtime login cannot write grants. RLS protects against missing predicates. Protect database credentials independently because the service selects the transaction identity.
* POST sync accepts up to 500 changes and 8 MiB, with a 512 KiB limit per canonical record. Other JSON requests allow 16 KiB except estimates, which allow 3 MiB. Use explicit `data: null` to delete. Core validates and canonicalizes records before storage. Settings are shared without device-only fields. A per-user row lock serializes revision assignment through commit. Identical replays succeed without advancing the revision. Stale writes to existing keys return the current record. A key missing after a restore accepts an insert even if the client remembers a prior revision. Only advance the read cursor from a successfully applied pull page. Pull requests default to 100 rows and allow 1–500. A byte cap can shorten a page. Keep pulling while `more` is true. Tombstones remain until account deletion.

## Estimates and privacy

The server checks a live grant and reserves quota in a short transaction before image processing or inference. The provider request runs outside that transaction. Both successful estimates and clarifying questions count. Failures release their reservation. Abandoned requests stop counting after three minutes. The provider may still bill failed attempts.

Photos must be JPEG, PNG or WebP data URLs of at most 2 MiB decoded, 8192 pixels on either side and 16 million pixels total. The server checks the format, decodes, applies orientation, flattens transparency and creates a fresh JPEG at up to 1280 pixels on the long edge. Metadata is discarded. Visible identifying details can still be in the photo. Only the submitted text, detail, locale and re-encoded image are sent as user input. No account identifier, saved history or tools are supplied. Treat the result as an estimate. The model can misidentify foods and portion sizes.

The [OpenRouter schema](https://openrouter.ai/docs/guides/features/structured-outputs) is strict. The server independently checks every returned field, nutrient bounds and energy consistency, recomputes totals and retries malformed output once. Energy checks include ethanol at 7 kcal/g and allow for lower energy from fiber. The ethanol field stays on the server. An energy mismatch alone lowers confidence to `low` so the estimate remains editable. [Image inputs](https://openrouter.ai/docs/guides/overview/multimodal/image-understanding) are inline. [Provider routing](https://openrouter.ai/docs/guides/routing/provider-selection) requires supported parameters, denies data collection and requests zero retention. **Also set the provider account to ZDR only, exclude safety retention and disable prompt logging.** Per-request ZDR can permit safety retention depending on account settings. Do not relax these controls to fix missing model routes. [Provider errors](https://openrouter.ai/docs/api_reference/errors-and-debugging) including those inside HTTP 200 responses are converted to generic unavailable or timeout errors. Nothing from an upstream error body is passed on.

The database stores normalized email, password hash, creation time, session and reset digests, expirations, sync revisions, record JSON and tombstones, grants and billing event references. Saved workouts, notes, food records and nutrition can disclose health information. A food entry explicitly saved and synced by a user includes its name and detail. Raw estimate prompts and images are never persisted by the service. Daily usage records contain random request IDs and dates. Rate buckets contain hashed subjects including addresses, which may still be linkable. Cleanup runs on startup and every 15 minutes and removes expired rows and usage older than yesterday.

API logs include random request ID, route template, status and elapsed time. Do not enable body, header, query parameter or database bind-value logging at proxies, observability agents or PostgreSQL. Protect CLI invocations because account email is a command argument. The SMTP provider receives the address and message. Account deletion cascades across live account data and removes account-specific buckets. Independent IP counters expire normally. Existing backups and upstream processors have their own retention periods. Encrypt data and backups, restrict operator access and enforce a documented retention and erasure policy.

## Entitlements and billing

Use the administrative credential in a restricted operator environment. A timed grant extends access through at least N days from now. It preserves a later existing expiry or permanent access. Omitting days makes the admin grant permanent. Revoking removes only the admin source.

```sh
export DATABASE_URL_FILE=/run/secrets/owner-url
burnout-server grant person@example.org estimates --days 30
burnout-server grant person@example.org estimates
burnout-server revoke person@example.org estimates
```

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

The [server workflow](../.github/workflows/server.yml) runs integration tests with PostgreSQL 17 and builds the image. Its kind job uses [smoke.py](../deploy/smoke.py) to exercise two accounts, a sync round trip, the access gate, a CLI grant, fake inference and persistence across a rolling restart. Metrics-based scaling needs metrics-server. A kind cluster without it can still run at the configured replica count.

### Production

1. Provision a dedicated backed-up PostgreSQL 17 database and owner with permission to manage the public schema. In that database have the DBA create `burnout_app` using `CREATE ROLE burnout_app LOGIN NOSUPERUSER NOCREATEROLE NOBYPASSRLS`, then set its password using the database secret manager or the interactive psql command `\password burnout_app`. Keep the owner and runtime identities separate. Require verified TLS and restrict connections to the cluster and administration network.
2. Build and publish the image to your private registry. Set the immutable release tag or digest in [production kustomization](../deploy/overlays/production/kustomization.yaml). Configure registry pull access. Set the HTTPS host and ingress class in [ingress.yaml](../deploy/overlays/production/ingress.yaml). Route the UI on the same origin. The sample ingress expects nginx-compatible settings, an 8 MiB body limit and at least 150 seconds of upstream read time.
3. Install the ingress controller, metrics-server and a CNI that enforces NetworkPolicy. Adjust [network.yaml](../deploy/base/network.yaml) for the ingress and monitoring namespaces, DNS, DB and mail ports. Restrict egress further to your DB, mail relay and approved HTTPS destinations with your network firewall. Adjust the [ConfigMap generator](../deploy/base/kustomization.yaml) for forwarding hops, model, quota and pool size. Size the DB for up to eight replicas plus surge.
4. Create the namespace and supply `burnout-runtime`, `burnout-migrator` and the ingress TLS certificate from your secret manager. The [Secret example](../deploy/overlays/production/secrets.example.yaml) is excluded from the overlay. The migrator needs only the owner's `DATABASE_URL`. The runtime Secret uses its own URL and optional mail and provider credentials. Limit access to Secret reads, pod creation, debugging and exec. Do not put secrets in image layers, manifests in Git or command history.
5. Review rendered manifests, deploy and verify readiness. For example, with secrets mounted as files on a trusted administrative machine, a minimal deployment with estimates and mail disabled uses

```sh
kubectl create namespace burnout
kubectl -n burnout create secret generic burnout-runtime --from-file=DATABASE_URL=/run/secrets/runtime-url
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

Each pod first runs `migrate` as an init container. SQLx uses a PostgreSQL advisory lock and validates checksums. Migrations are embedded and forward only. Never edit an applied migration. Use a new numbered file, keep changes compatible with old replicas and perform lengthy backfills separately. For an incompatible release, stage schema expansion, application rollout and later cleanup. Roll back the image only while the schema remains compatible. `/healthz` checks process liveness and `/readyz` checks DB access and every embedded checksum. The metrics port is separate from the public Service. Monitor 5xx rates, readiness, pool pressure, database storage and reset delivery failures. SIGTERM stops accepting new connections and drains active requests.

## Backups, restore and rotation

* Enable encrypted managed snapshots and point-in-time recovery with separate access controls. For a logical backup, use the **owner** with a protected libpq service and password file. For example, `PGSERVICE=burnout-owner pg_dump --format=custom --file=/secure/burnout.dump`. Store the encrypted archive off-cluster. Back up role definitions and secret-manager configuration separately. A runtime-role dump may miss rows or fail under RLS.
* Regularly restore into an isolated, empty database with the owner and runtime role provisioned. Use `PGSERVICE=burnout-restore pg_restore --exit-on-error --single-transaction --no-owner --dbname=burnout_restore /secure/burnout.dump` as its owner. Preserve ACLs and confirm that ownership of security-definer functions is correct. Check row counts and RLS using separate roles. Invalidate restored sessions and reset codes, remove stale pending usage and reapply erasures and billing changes made after the snapshot before exposing it. Run the matching image's migrations and check readiness and isolation. For an incident, pause writes during cutover and retain the old database read-only until verification. If recovery rolled revisions back, preserve device data and reconcile from a full pull before resuming incremental sync with old cursors.
* For mail or OpenRouter, issue replacement credentials, update the runtime Secret, run `kubectl -n burnout rollout restart deployment/burnout`, wait for rollout success, verify the feature and revoke the old credentials. Rotate the DB login using a second unprivileged login inheriting `burnout_app` during the rollout. Drain old connections before disabling the previous login. Rotate the owner password separately and update the migrator Secret before another rollout. Keep the schema owner identity stable. Rotate the TLS Secret through the ingress controller. There is no signing secret for sessions. To invalidate all sessions after a compromise, delete the session and reset rows in an owner transaction.
