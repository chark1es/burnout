# Burnout 2: redesign, accounts, food, 3D figure

This is the contract for the second version. It extends [ARCHITECTURE.md](ARCHITECTURE.md); where they differ, this file wins.
Existing behaviour stays: workouts, streak rules, timer, health, widgets, import/export, OTA, offline use.

## Stages

1. Contract and design tokens (this file)
2. In parallel: backend; core data model + sync + native host; UI shell and screens
3. Integration: sync, food estimates, sign-in
4. CI: server tests, image build, Kubernetes smoke test, browser and device flows

## Decisions

| Topic | Decision | Why |
|---|---|---|
| Accounts | Optional. Resend delivers an 8-digit code for sign-in. The first verification creates the account. | Nobody loses access to an app that works offline. AI estimates need an account. |
| Backend | Rust, axum, sqlx, PostgreSQL 17 | Shares the domain types and validation with the app. |
| Sessions | Opaque random 256-bit tokens, stored hashed, revocable, 30-day sliding expiry and a 180-day lifetime. Native: Bearer, kept in Keychain / Keystore by the host, never visible to the WebView. Browser: HttpOnly, Secure, SameSite=Strict cookie plus a required custom header. | Revocation and "sign out everywhere" without JWT pitfalls. |
| Sync | Record level, local first, revision based | Local edits are instant and work offline; two devices do not overwrite each other. |
| Nutrition | OpenRouter, server only, strict JSON schema, totals computed by the server | Key never reaches the client; no trust in model arithmetic. |
| Paid access | `entitlements` table checked on the server; grants come from a source (`admin` now, a payment provider later) | A provider can be added as one more source without touching the feature. |

## Design system: "Sunrise, compact" in Ember

Chosen by the owner on 29 December 2026. Inspired by Cloudflare's current look: white space, near-black medium-weight type, thin hairlines, pill buttons, one vivid orange.

An ember panel at the top of a screen carries the one number that matters there (streak, calories, rest time). Everything below is quiet and compact. Primary buttons are ink, not orange, so the panel stays the only large colour. No second hue, card grids, emoji or decorative icons.

| Token | Light | Dark | Use |
|---|---|---|---|
| `--ground` | #FFFFFF | #141210 | page |
| `--well` | #F6F4F1 | #221F1C | inputs, thumbnails, empty cell |
| `--line` | #ECE9E5 | #312C28 | hairlines |
| `--ink` | #262320 | #F7F3EE | text, primary button |
| `--ink-2` | #6E6760 | #A9A199 | secondary text |
| `--accent` | #D43E08 | #FF7A45 | links, selection, focus |
| `--on-accent` | #FFFFFF | #1F0B02 | text on accent |
| `--panel` | #D43E08 | #C23A08 | top panel, status bar strip |
| `--glow`, `--glow-2` | #FFC46B, #F98237 | #F2A04A, #E0641F | light at the panel's foot |
| `--on-panel` | #FFFFFF | #FFFFFF | text on the panel |
| `--a1..--a4` | #FBD5C3 #F39A6F #D43E08 #7E2303 | #44200F #8A3611 #DB5A26 #FFB491 | graph intensity on the page and in widgets |

On the panel the graph is white at 15, 36, 58, 80 and 100 % opacity: still one colour, more or less of it.

Type: **Host Grotesk** (OFL, self-hosted), 450 for text, 550-600 for emphasis and numerals, tight tracking on large sizes, tabular figures in columns.
Scale: 13 / 15 / 17 / 20 / 30 / 50 / 76. Space: 4 px grid, 18 px gutter. Radius: pills for buttons, 18 px fields, 14 px thumbnails, 30 px panel foot and sheets, 5 px graph cells.
Motion: 320 ms `cubic-bezier(.32,.72,0,1)` for screens and sheets, 160 ms for controls; transform and opacity only; reduced motion respected. Never change an inherited property or `inert` on a whole screen as it moves: that restyles every element on it. Figures rest until the screen has settled.
Theme follows the phone, with an override under You.

**Streak**: up to two rest days between workouts by default (owner's decision); under You people can choose 0, 1 or 2. Train says "Log a set today" only on the last day before the streak would end.

## Ownership

| Area | Paths |
|---|---|
| Backend | `crates/api`, `server/`, `deploy/`, `compose.yaml`, `compose.dev.yaml`, `docs/BACKEND.md`, server jobs in CI |
| Core + native | `crates/core`, `src-tauri`, `crates/plugin`, `docs/DATA_FORMAT.md`, native parts of CI |
| Figure | `crates/anim`, `crates/anim-ui` |
| UI | `crates/ui` |

## Core model v2 (`crates/core`)

`SCHEMA_VERSION = 2`. Loading or importing version 1 migrates without loss. The host keeps the untouched v1 file as `state.v1.json`. All numbers are integers.

```rust
AppState { .., foods: Vec<FoodEntry> }
Settings { .., theme: Theme /*System|Light|Dark*/, food_mode: FoodMode /*Estimate|Manual*/, kcal_target: Option<u32>, protein_target_mg: Option<u32> }
pub struct Nutrition { kcal: u32, protein_mg: u32, carbs_mg: u32, fat_mg: u32, fiber_mg: Option<u32>, sugar_mg: Option<u32>, sat_fat_mg: Option<u32>, sodium_mg: Option<u32> }
pub struct FoodItem { name: String, amount: String, nutrition: Nutrition }
pub struct FoodEntry { id, day: String /*frozen local day*/, tz_offset_min: i32, at_ms: i64, name: String, detail: String, nutrition: Nutrition, source: FoodSource /*Manual|Estimate*/, edited: bool, items: Vec<FoodItem> }
impl AppState {
  fn add_food(&mut self, FoodEntry) -> Result<(), String>;
  fn edit_food(&mut self, FoodEntry) -> Result<(), String>;      // same id
  fn delete_food(&mut self, id: &str) -> Option<FoodEntry>;       // returned for Undo
  fn foods_on<'a>(&'a self, day: &'a str) -> impl Iterator<Item = &'a FoodEntry>; // by at_ms
  fn food_totals(&self, day: &str) -> Nutrition;                  // optional fields: sum of known values, None if none known
  fn recent_foods(&self, limit: usize) -> Vec<&FoodEntry>;        // unique by name, newest first
}
```

### Sync (`core::sync`, pure)

The client syncs shared settings, exercises, animations, finished workouts and food. The diary keeps pending food and set deletions, a checkpoint and a one-time flag for Replace or Undo. These stay out of exports. Removing the last set deletes a workout.

1. Call `SyncState::prepare` before pulling. Missing rows or sets without explicit deletions invalidate their baselines and rewind the cursor once. An older diary checkpoint starts account recovery. A committed Replace or Undo starts a fresh merge with phone priority.
2. Check `SyncState::restart` on every pull page. A changed server generation discards the page and old revisions and starts over at zero with phone priority. The first value initializes the generation.
3. Apply each page on a validated copy with `apply_page`. When both sides changed, merge workouts by set ID. Edits beat deletions and the device in use wins conflicting edits. Open forms apply only changed fields to the latest record.
4. Use `changes` for upserts and explicit deletions. Save the outstanding batch with `begin_push` before sending it. Call `acknowledge(&mut SyncState, &mut AppState, Vec<api::PushResult>)` against the live diary to retire acknowledged deletions. After each page or acknowledgement, assign a shared checkpoint and save the diary before its metadata.

First sign-in combines the phone and account diaries. The client refuses to mix accounts. Signing out syncs first and requires confirmation before discarding unsynced changes.

## HTTP API (`crates/api` holds the serde types used by server and app)

The base path is `/v1`. Requests and replies use JSON. Client revision 3 uses `X-Burnout-Client: app` for native clients and `X-Burnout-Client: web` for browsers. Errors have the shape `{ "error": { "code", "message", "retry_after_s"? } }`. The code is stable and the message is plain language.

| Method and path | Body -> result |
|---|---|
| `GET /config` | `{ min_client, sign_in: bool, estimates: bool }`. The `sign_in` flag indicates whether email delivery is configured. |
| `POST /auth/code` | `{ email }` -> `{ challenge, expires_in_s, resend_in_s }` for new and existing addresses alike |
| `POST /auth/verify` | `{ challenge, code, device }` -> `{ user, token? }`. Creates the account on first use. Only native clients receive a token in the body. |
| `POST /auth/logout`, `POST /auth/logout-all` | Revoke the current session or all sessions (204) |
| `GET /me` | `{ user: { id, email, name: { first, last }, created_at }, entitlements: [{ feature, expires_at? }], estimates: { used, limit, resets_at } }` |
| `POST /me/name` | Signed in, `{ first, last }` -> the updated `user`. Up to 50 characters each. The last name can be empty. |
| `POST /me/delete-code` | Signed in, no body -> `{ challenge, expires_in_s, resend_in_s }`. Sends a separate deletion code to the account email. |
| `DELETE /me` | Signed in, `{ challenge, code }` from the deletion flow -> account and associated records deleted (204) |
| `GET /sync?since=<cursor>&limit=` | `{ generation, records: [Record], cursor, more }` |
| `POST /sync` | `{ changes: [Change] }` (max 500) -> `{ results: [PushResult], cursor }` |
| `POST /nutrition/estimate` | `{ text, detail?, image? (data URL, max 2 MB, jpeg/png/webp), locale, web_search? (default false) }` -> see below |

The requesting device keeps the random challenge. Enter the 8-digit code as a string, including any leading zeroes. Each challenge allows five attempts and expires after 10 minutes. Successful verification consumes the code and invalidates other outstanding codes for the address. The app offers a resend after 30 seconds. Delivery limits are 5 per address in 15 minutes, 10 per address per hour and 20 per IP per hour.

`Record { kind, id, rev, deleted, data }`, `Change { kind, id, base_rev, data | null }`, `PushResult = ok { rev } | conflict { record } | rejected { reason }`.

Estimate result: `{ "status": "ok", "estimate": { name, items: [FoodItem], total: Nutrition, confidence: "low"|"medium"|"high", assumptions: [string] } }` or `{ "status": "unclear", "question": string }`.
Error codes include `entitlement_required` (402), `quota_reached` (429), `rate_limited` (429), `estimate_unavailable` (503), `estimate_timeout` (504), `invalid_image` (422), `email_unavailable` (503), `invalid_code` (422 for a wrong, used, expired or exhausted code), `signed_out` (401), `client_outdated` (426).

## Account and sync host commands

| Command | Behaviour |
|---|---|
| `account_info` | `{ configured: bool, signed_in: bool }`; base URL from build-time `BURNOUT_API_URL` |
| `account_request { method, path, body? }` | `{ status, body }`. Only paths under `/v1` on the configured origin. The host adds the session token except for requesting and verifying sign-in codes. It stores the token after successful verification, strips the top-level `token` from replies and passes the challenge to the UI. An authenticated 401 `signed_out` clears the token. |
| `account_forget` | removes the token |
| `load_sync`, `save_sync { json }`, `clear_sync` | sync metadata next to the state file |
| `wipe_account_data` | Forgets the session before removing state, restore points and sync metadata. If token removal fails, the diary stays intact. Returns `{ cleanup: bool }` to report whether extra device cleanup, including widgets and temporary exports, also succeeded. |

The browser build uses `fetch` on the same origin with the cookie.

## Navigation and touch

A layered stack: every screen stays mounted under the one above it, so going back restores scroll and state, and a swipe can reveal it.
- iOS and browser: a 22 px strip at the left edge starts an interactive back swipe when the stack is deeper than one. It never starts elsewhere, so graph scrolling and figure rotation are unaffected.
- Android: the system back gesture goes through the existing bridge.
- Back closes, in order: keyboard, menu or dialog, sheet, screen. Unsaved edits ask first.
- Sheets drag down to close from their handle or when scrolled to the top.
- `--safe-top`, `--safe-bottom`, `--safe-left`, `--safe-right` and `--keyboard` (px) are set by the host on Android and derived from `env()` and `visualViewport` elsewhere.

## Figure

The 3D figure is on the [backlog](BACKLOG.md). The animated 2D figure and its editor stay, with their version 1 data format.
