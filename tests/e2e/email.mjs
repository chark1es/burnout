import assert from 'node:assert/strict';

// Read only after the app confirms delivery. Keep leading zeroes.
export async function latestCode(email) {
  const response = await fetch('http://127.0.0.1:8081/emails?to=' + encodeURIComponent(email), {
    signal: AbortSignal.timeout(5000),
  });
  assert.ok(response.ok, 'Could not read the test inbox');
  const [message] = await response.json();
  const code = message?.subject.match(/^(\d{8}) is your Burnout code$/)?.[1];
  assert.ok(message?.to === email && code, 'Missing Burnout email or code');
  return code;
}
