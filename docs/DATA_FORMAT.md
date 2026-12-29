# Burnout backup format, version 1

A backup is one UTF-8 JSON object, at most 20 MiB (20,971,520 bytes). Export files are plain text. Anyone with a copy can read the workouts. The checksum detects accidental changes and provides no proof of authorship. Share backups only with people you trust.

## Envelope

| Key | Type and meaning |
| --- | --- |
| `format` | Literal string `burnout-export` |
| `version` | Integer `1`, the file format version |
| `exported_at_ms` | UTC Unix timestamp in milliseconds |
| `app_version` | Nonblank version string, at most 128 bytes |
| `checksum` | Lowercase hexadecimal SHA-256 of canonical `data` |
| `data` | Saved state with `schema_version` 1 and **no** `active` field |

For canonical bytes parse `data` as a Rust `serde_json::Value` with `float_roundtrip` enabled. Call `sort_all_objects()` recursively (lexical key order) and `serde_json::to_vec` with no extra whitespace or newline. Arrays retain their original order. JSON numbers retain integer versus floating-point representation. For interoperability use the Rust exporter as the reference, especially for pose coordinates. Only the data object is covered by the checksum.

## Data

IDs are nonempty strings of at most 128 ASCII letters, digits, dots, underscores or hyphens. IDs are unique within each collection, including set IDs across all workouts. Names and other user text use Unicode. Timestamps are integer milliseconds in the range 0 through 253370764799999. All fields are required except the nullable fields. Unknown fields are ignored on reading a supported version and may be discarded on export.

- `settings` contains `unit` (`kg` or `lb`), `streak_rest_days` (0–3), `default_rest_secs` (1–3600), `week_start` (`sunday` or `monday`) and booleans `haptics`, `sound`, `onboarded`, `health_enabled` and `auto_update`. The health preference conveys no system permission.
- `exercises` holds up to 5,000 items. Each has `id`, nonblank `name` (100 characters), `kind` (`machine`, `free_weight`, `bodyweight`, `cardio`), `measure` (`reps` or `seconds`), `muscles` (120 characters), `tip` (1,000 characters), nullable `rest_secs` (1–3600), nullable `animation_id` referencing an included animation, and flags `custom` and `archived`.
- `workouts` holds up to 50,000 completed workouts. Each has `id`, `day` (YYYY-MM-DD), `tz_offset_min` (−720 through +840, east positive), `started_at_ms`, `ended_at_ms`, `note` (4,000 characters) and `sets`. The day must match the start timestamp adjusted by the saved offset. All sets count toward that same day, even across midnight.
- `sets` contains 1–1,000 entries per workout, in chronological order within the workout interval. Each has `id`, `exercise_id` referencing an included exercise, `at_ms`, `reps` (integer 1–86,400, measured in seconds for timed exercises) and `weight_g` (integer 0–2,000,000 grams, zero for no added weight). Unit changes never rewrite grams.
- `animations` holds up to 2,000 complete movements including starters. Each has `id`, `name`, `figure`, `prop`, `starter` and 1–12 `keyframes`. Each frame stores a `pose`, `hold_ms` and `move_ms` to the next pose, wrapping to the first. The precise joint, figure, timing and prop definitions and range checks live in [burnout-anim](../crates/anim/src/lib.rs). Nonfinite numbers are invalid.

The local state may also contain an unfinished workout under `active.workout`, with null `ended_at_ms`, an optional `current_exercise_id` and optional `timer` containing `exercise_id`, `started_at_ms` and `duration_secs`. Finish before exporting to include these sets. Neither health readings nor operating system permissions are stored or exported.

## Import and recovery

Burnout verifies the envelope and checksum, dispatches the version through the migration function, validates all records and references and shows counts. This release accepts only format and schema version 1. Unsupported versions fail closed.

**Merge** keeps local settings and records with matching IDs and appends missing exercises, animations and workouts. Repeated merges are idempotent. **Replace** takes the complete imported state including preferences. Both sort workouts by start time. Import is unavailable during an active workout. The combined candidate must pass the same validation, including global set ID uniqueness and size limits. Failures leave live state intact.

Before installing a valid candidate the app saves a separate local copy of the previous state. Restore it from Settings. A later successful import replaces this restore point. The browser preview uses separate local storage from the native app.
