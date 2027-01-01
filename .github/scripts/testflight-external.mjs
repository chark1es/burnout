// Give the build this run uploaded to the external TestFlight testers.
// Apple reviews the first build of each version. Testers are notified on approval.
// Safe to run again: it skips whatever is already done.
import { createPrivateKey, sign } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { setTimeout as sleep } from 'node:timers/promises';

const { ASC_KEY_ID, ASC_ISSUER_ID, ASC_PRIVATE_KEY_BASE64, TESTFLIGHT_GROUP, BUILD_NUMBER } = process.env;
const BUNDLE_ID = 'dev.spwnd.burnout';
const WAIT_MINUTES = 60;

if (!ASC_KEY_ID && !ASC_ISSUER_ID && !ASC_PRIVATE_KEY_BASE64) {
  console.log('No App Store Connect key, so nothing was uploaded.');
  process.exit(0);
}
const fail = message => { console.error(`::error::${message}`); process.exit(1); };
if (!ASC_KEY_ID || !ASC_ISSUER_ID || !ASC_PRIVATE_KEY_BASE64) fail('Set all three ASC secrets.');
if (!TESTFLIGHT_GROUP || !/^\d+$/.test(BUILD_NUMBER ?? '')) fail('Set TESTFLIGHT_GROUP and BUILD_NUMBER.');
const key = createPrivateKey(Buffer.from(ASC_PRIVATE_KEY_BASE64, 'base64'));

// Apple accepts tokens for at most 20 minutes, so each request signs its own.
function token() {
  const part = value => Buffer.from(JSON.stringify(value)).toString('base64url');
  const iat = Math.floor(Date.now() / 1000);
  const body = `${part({ alg: 'ES256', kid: ASC_KEY_ID, typ: 'JWT' })}.${part({ iss: ASC_ISSUER_ID, iat, exp: iat + 300, aud: 'appstoreconnect-v1' })}`;
  return `${body}.${sign('sha256', Buffer.from(body), { key, dsaEncoding: 'ieee-p1363' }).toString('base64url')}`;
}
async function request(method, path, data) {
  const res = await fetch(`https://api.appstoreconnect.apple.com/v1/${path}`, {
    method,
    headers: { Authorization: `Bearer ${token()}`, ...(data && { 'Content-Type': 'application/json' }) },
    body: data && JSON.stringify({ data }),
    signal: AbortSignal.timeout(30_000),
  });
  const text = await res.text();
  if (res.ok) return text ? JSON.parse(text) : {};
  let reason = text.slice(0, 500);
  try { reason = JSON.parse(text).errors.map(e => e.detail).join(' '); } catch {}
  const hint = res.status === 403 ? ' The key needs the App Manager role.' : '';
  throw Object.assign(new Error(`App Store Connect answered ${res.status}: ${reason}${hint}`), { status: res.status });
}
// Only reads are retried. Apple has short outages, and processing takes a while anyway.
async function get(path) {
  for (let attempt = 1; ; attempt++) {
    try { return await request('GET', path); }
    catch (error) {
      if (attempt === 5 || (error.status && error.status < 500 && error.status !== 429)) throw error;
      await sleep(10_000 * attempt);
    }
  }
}

async function processed(app) {
  const until = Date.now() + WAIT_MINUTES * 60_000;
  while (Date.now() < until) {
    const { data: [build] } = await get(`builds?filter[app]=${app}&filter[version]=${BUILD_NUMBER}&limit=1`);
    const state = build?.attributes.processingState ?? 'not listed yet';
    if (state === 'VALID') return build.id;
    if (state === 'FAILED' || state === 'INVALID') fail(`Apple could not process build ${BUILD_NUMBER} (${state}).`);
    console.log(`Build ${BUILD_NUMBER}: ${state}`);
    await sleep(30_000);
  }
  return fail(`Apple was still processing build ${BUILD_NUMBER} after ${WAIT_MINUTES} minutes. Run this job again later.`);
}

// The first paragraph of the release commit, such as "Move screens on springs, …".
function whatToTest() {
  const [first = ''] = execFileSync('git', ['log', '-1', '--format=%b'], { encoding: 'utf8' }).trim().split(/\n\s*\n/);
  return (/^[\w-]+: /.test(first) ? '' : first.slice(0, 4000)) || 'Try what you use most and report anything slow, cut off or confusing.';
}

try {
  const { data: [app] } = await get(`apps?filter[bundleId]=${BUNDLE_ID}`);
  if (!app) fail(`The key cannot see ${BUNDLE_ID}.`);
  const groups = (await get(`apps/${app.id}/betaGroups?limit=200`)).data;
  const group = groups.find(g => g.attributes.name === TESTFLIGHT_GROUP && !g.attributes.isInternalGroup);
  if (!group) fail(`TestFlight has no external group named "${TESTFLIGHT_GROUP}".`);

  const id = await processed(app.id);
  const build = { type: 'builds', id };
  const relationships = { build: { data: build } };

  const notes = (await get(`builds/${id}/betaBuildLocalizations`)).data.find(n => n.attributes.locale === 'en-US');
  if (!notes) {
    await request('POST', 'betaBuildLocalizations', { type: 'betaBuildLocalizations', attributes: { locale: 'en-US', whatsNew: whatToTest() }, relationships });
  } else if (!notes.attributes.whatsNew) {
    await request('PATCH', `betaBuildLocalizations/${notes.id}`, { type: 'betaBuildLocalizations', id: notes.id, attributes: { whatsNew: whatToTest() } });
  }

  const members = (await get(`betaGroups/${group.id}/relationships/builds?limit=200`)).data;
  if (!members.some(b => b.id === id)) await request('POST', `betaGroups/${group.id}/relationships/builds`, [build]);

  const submitted = (await get(`betaAppReviewSubmissions?filter[build]=${id}`)).data[0];
  const review = submitted ?? (await request('POST', 'betaAppReviewSubmissions', { type: 'betaAppReviewSubmissions', relationships })).data;
  console.log(`Build ${BUILD_NUMBER} is in "${TESTFLIGHT_GROUP}". Apple review: ${review.attributes.betaReviewState}`);
} catch (error) {
  fail(error.message);
}
