# Burnout data and backups, version 2

A backup is one plain-text UTF-8 JSON object up to 20 MiB (20,971,520 bytes). Anyone with a copy can read the workout and food diaries. The checksum detects accidental damage and provides no proof of authorship. Share backups only with people you trust.

## Backup envelope

| Key | Type and meaning |
| --- | --- |
| `format` | Literal string `burnout-export` |
| `version` | Integer `2` for new exports. Imports also accept `1`. |
| `exported_at_ms` | UTC Unix timestamp in milliseconds |
| `app_version` | Nonblank version string up to 128 bytes |
| `checksum` | Lowercase hexadecimal SHA-256 of canonical `data` |
| `data` | Saved state whose `schema_version` equals `version`. The `active` field must be absent, even if null. |

For canonical bytes, parse `data` as a Rust `serde_json::Value` with `float_roundtrip` enabled. Call `sort_all_objects()` recursively for lexical key order and serialize with `serde_json::to_vec`, with no extra whitespace or newline. Arrays retain their order. Integer and floating-point representations remain distinct, which matters for animation data. The checksum covers only the original data object, before any migration.

## Saved state

Schema 2 stores `schema_version`, `settings`, `exercises`, `workouts`, `animations`, `foods` and optionally `active` and `local`. The compact saved state must fit within 20 MiB. The export envelope also counts toward the backup file limit.

IDs use 1–128 ASCII letters, digits, dots, underscores or hyphens. Each collection has unique IDs. Set IDs are unique across all workouts, including the current one. Text lengths count Unicode scalar values unless specified in bytes. Numeric fields are integers except for the figure and pose measurements. Timestamps count UTC milliseconds since the Unix epoch, from 0 through 253370764799999. Nullable fields may be omitted. Reading a supported version ignores unknown fields, which may be discarded on export.

### Preferences

| Settings key | Allowed values |
| --- | --- |
| `unit` | `kg` or `lb` for every weight shown |
| `height_unit` | Optional `cm` or `ft`. Missing means `cm` with `kg` and `ft` with `lb` |
| `streak_rest_days` | 0–3 |
| `default_rest_secs` | 1–3,600 |
| `week_start` | `sunday` or `monday` |
| `theme` | `system`, `light` or `dark` |
| `food_mode` | `manual` or `estimate` |
| `kcal_target` | null or 1–10,000 kilocalories |
| `protein_target_mg` | null or 1–1,000,000 milligrams |
| `haptics`, `sound` | Booleans |
| `body` | Optional object, described below |
| `onboarded`, `health_enabled`, `auto_update`, `journal_consent`, `share_location` | Booleans that belong to one device. Exports omit them and imports ignore them. |

`body` holds nullable `height_mm` (1,000–2,500), nullable `birth_year` (1900–2100), nullable `sex` (`female` or `male`), `activity` (`low`, `light`, `medium` or `high`), `goal` (`lose`, `keep` or `gain`) and `weights`, an object of up to 5,000 local YYYY-MM-DD days with body weight in grams (25,000–400,000). A missing `body` means nobody has answered yet, or that an older version wrote the record. It never deletes the details another copy has.

The health and location preferences convey no system permission. Health readings, operating system permissions, photos, account credentials and sync metadata stay out of exports.

### Workouts and movements

- `exercises` holds up to 5,000 items. Each has `id`, nonblank `name` (100 characters), `kind` (`machine`, `free_weight`, `bodyweight`, `cardio`), `measure` (`reps` or `seconds`), `muscles` (120 characters), `tip` (1,000 characters), nullable `rest_secs` (1–3,600), nullable `animation_id` referencing an included animation, and flags `custom` and `archived`.
- `workouts` holds completed workouts. The limit is 50,000 including an active workout. Each has `id`, `day` (YYYY-MM-DD), `tz_offset_min` (−720 through +840, east positive), `started_at_ms`, `ended_at_ms`, `note` (4,000 characters) and `sets`. The day must match the start timestamp adjusted by the saved offset. All sets count toward that day, even across midnight.
- `sets` contains 1–1,000 entries per completed workout, in chronological order within the workout interval. Each has `id`, `exercise_id` referencing an included exercise, `at_ms`, `reps` (1–86,400, measured in seconds for timed exercises) and `weight_g` (0–2,000,000 grams, zero for no added weight). Unit changes never rewrite grams.
- `animations` holds up to 2,000 complete movements including starters. Each has `id`, `name`, `figure`, `prop`, `starter` and 1–12 `keyframes`. The figure stores height, limb, torso and head scales, stroke thickness and colour. Each frame stores a 2D `pose`, `hold_ms` and `move_ms` to the next pose, wrapping to the first. Hip coordinates use a 320 × 320 stage with positive y down. Limb, neck and torso angles are absolute degrees clockwise from the right. A pose may add `open` (degrees arms and legs swing out to the side, -30 to 100) and `toes` (degrees each foot points down, -120 to 120), both left out when zero. A movement may add `rig`, the machine to draw instead of `prop`. Older apps ignore all three and draw `prop`; an unknown `rig` reads as none. A new diary stores the first twelve built-in movements. The app shows every built-in movement from its own copy, so no diary needs the others. [burnout-anim](../crates/anim/src/lib.rs) defines the figure, joints, timing, props and validation.
- Local state can hold an unfinished workout under `active.workout`, with null `ended_at_ms`, zero or more sets, an optional `active.current_exercise_id` and an optional `active.timer` containing `exercise_id`, `started_at_ms` and `duration_secs`. Finish before exporting or syncing to include those sets.

### Food diary

The `foods` array holds up to 100,000 entries within the file limit. There is no per-day entry limit. Food never changes activity graph levels or workout streaks.

| Entry key | Meaning |
| --- | --- |
| `id`, `at_ms` | Unique food ID and timestamp |
| `tz_offset_min`, `day` | Original UTC offset (−720 through +840) and the local YYYY-MM-DD at `at_ms` using that offset. Travel and daylight saving changes leave the day fixed. |
| `name`, `detail` | Nonblank name up to 200 characters and detail up to 1,000 characters |
| `source`, `edited` | `manual` or `estimate`, and a boolean edit flag |
| `nutrition` | Totals for this entry, including any user corrections |
| `items` | Up to 40 objects, each with nonblank `name` and `amount` strings of up to 200 characters each, plus its own `nutrition` |

A nutrition object requires `kcal` (0–10,000), `protein_mg`, `carbs_mg` and `fat_mg`. The fields `fiber_mg`, `sugar_mg`, `sat_fat_mg` and `sodium_mg` are nullable. Sodium ranges from 0 to 50,000 mg. Other milligram fields range from 0 to 1,000,000. Null means unknown and zero means a known zero. Day totals sum the entry totals once, excluding the item breakdown. Optional fields sum known values and stay unknown if the day has none. Totals saturate at the largest unsigned 32-bit value.

## Import and recovery

Burnout checks the envelope and checksum, migrates the data, validates records and references, then shows counts. Versions 1 and 2 are supported and the envelope and schema must agree. Version 1 gains an empty food diary, system theme, manual food entry and unset targets. The 2D animation format is unchanged, so imported poses and timing carry over directly. Loading a saved v1 state preserves unfinished workouts and timers. Native upgrades validate the converted copy, save the original bytes as `state.v1.json`, then atomically replace `state.json`. A failed conversion leaves the original file in place.

**Merge** keeps local preferences and matching IDs, adds weigh-ins for days without one, then appends missing exercises, animations, workouts and foods. Repeating a merge adds nothing. **Replace** takes the full imported state including preferences. Both sort workouts by start time. Import requires finishing any active workout. The combined candidate must pass the same validation, including set ID uniqueness and size limits. Failure leaves live state intact.

The app stages a copy of the previous state for Undo. The diary write commits the import and selects that restore point. A failed write leaves the prior diary, restore point and sync baselines in place. Browser storage is separate from native app storage.

Replace and Undo record the request in the new diary. Only after it is saved does sync start a full pull, preferring the chosen copy for matching records and sets. This includes values that match an older account revision. Account-only records and sets come back on that pull. Merge clears pending deletions for entries it adds back.

## Account sync

The wire kinds are `settings` (ID `settings`), `exercise`, `animation`, `workout` and `food`. Preferences omit the five device flags. If both sides changed them, each preference keeps the side that changed it. If both changed the same one, the later sync wins. Each field of `body` counts as a preference. If both sides changed `weights`, the result has the days of both, so a weigh-in one of them removed can return. A push without `body` or `height_unit` comes from an older version, so the server keeps the stored ones. Only finished workouts sync. Each record uses the saved-state shape for that item. A null change payload deletes a record.

The diary’s optional `local` object holds a `checkpoint`, a one-time `replace` flag and hashes of explicitly deleted foods (`foods`, by ID) and sets (`sets`, by workout ID then set ID). Removing the last set deletes the workout. Adding a record back cancels its deletion. Push acknowledgements and completed pulls retire resolved deletions. Exports omit `local` and imports ignore it.

Native `sync.json` stores the owner ID, server `generation`, pull cursor, matching `checkpoint` and a `known` map keyed by `kind/id`. Entries carry the server revision and canonical content hash. An empty hash records a deletion. Workout entries also keep hashes by set ID for three-way merges. An optional pending record waits for dependencies from later pages. The `sent` map holds the outstanding batch so an Undo survives a lost reply. Acknowledgements never advance the pull cursor.

Save the diary before its updated checkpoint and baselines. A newer diary can replay an interrupted page. An older checkpoint triggers recovery with account priority for matching records. Missing records or sets without a matching deletion invalidate only the affected baselines and rewind the cursor for a full pull. The first generation initializes the metadata. A changed generation invalidates every revision, even between pages. Sync starts again from zero with phone priority before pushing.

A device wipe removes local data, sync metadata, recovery files and the widget snapshot. Backups already shared or saved outside the app remain with their recipients.
