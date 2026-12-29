import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

// Built from 98f1832:docs/DATA_FORMAT.md and crates/anim/src/lib.rs. The
// canonical checksum covers the original floating point values (1.0, etc).
// Upload the bytes as-is, without a JSON.stringify round trip.
export const backup = readFileSync(new URL('./v1.json', import.meta.url));
export const legacy = JSON.parse(backup).data;

export function migrated(data) {
  assert.equal(data.schema_version, 2);
  assert.deepEqual(data.workouts, legacy.workouts);
  assert.deepEqual(data.exercises, legacy.exercises);
  for (const [key, value] of Object.entries(legacy.settings)) assert.equal(data.settings[key], value, key);
  assert.deepEqual(data.foods, []);
  assert.deepEqual(data.animations, legacy.animations);
}
