import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { ai, day, meal, send, ui } from './selectors.mjs';
import { latestCode } from './email.mjs';
import { proxy } from './proxy.mjs';
import { addFood, button, compose, foldPad, food, guest, introduce, openPad, see, skipPlan, start, state, suite, tap, top, visible } from './web.mjs';

const signIn = 'Sign in or create an account';
const endpoint = '/v1/nutrition/estimate';
const tokens = new Set();
const leaks = new Set();

// Inspect the JS-visible surface, never print bearer values or cookie headers.
function inspect(value, where) {
  if (/\bfake\b|sk-or-|"(?:token|api[_-]?key|authorization)"\s*:|Bearer\s+[\w-]+/i.test(value)
    || [...tokens].some(token => value.includes(token))) leaks.add(where);
}

async function clean(page) {
  const snapshot = await page.evaluate(() => [
    document.documentElement.outerHTML, document.cookie, JSON.stringify(localStorage), JSON.stringify(sessionStorage),
  ]);
  snapshot.forEach((value, i) => inspect(value, ['page', 'cookie', 'localStorage', 'sessionStorage'][i]));
  assert.equal(await page.evaluate(async () => (await indexedDB.databases()).length), 0, 'Unexpected database in browser');
}

async function signedIn(page) {
  await visible(top(page).getByRole('navigation'));
  assert.equal(await page.evaluate(() => localStorage.getItem('burnout.pending-code')), null);
  const cookie = (await page.context().cookies()).find(c => c.name === '__Host-burnout');
  assert.ok(cookie?.httpOnly && cookie.secure && cookie.sameSite === 'Strict' && cookie.path === '/', 'Missing protected session cookie');
  tokens.add(cookie.value);
  await clean(page);
}

async function requestCode(page, email) {
  await top(page).locator(ui.email).fill(email);
  await tap(page, 'Email me a code');
}

async function sentCode(page, email) {
  await see(page, 'We sent an 8-digit code to ' + email + '.');
  return latestCode(email);
}

async function enter(page, email, known = false) {
  await requestCode(page, email);
  await top(page).locator(ui.code).fill(await sentCode(page, email));
  if (!known) await introduce(page, 'Test', 'Person');
  await skipPlan(page);
  await signedIn(page);
}

async function account(page, email) {
  await tap(page, 'You');
  await top(page).getByRole('button', { name: email }).click();
  await visible(button(page, 'Sync now'));
}

async function api(page, path, body) {
  return page.evaluate(async ({ path, body }) => {
    const res = await fetch(path, {
      method: body ? 'POST' : 'GET', headers: { 'X-Burnout-Client': 'web', 'Content-Type': 'application/json' },
      body: JSON.stringify(body), signal: AbortSignal.timeout(8000),
    });
    return { status: res.status, data: await res.json() };
  }, { path, body });
}

async function sync(page) {
  await Promise.all([
    page.waitForResponse(r => r.url().includes('/v1/sync?') && r.ok()),
    tap(page, 'Sync now'),
  ]);
  await see(page, 'Up to date');
  await clean(page);
}

async function cleared(page) {
  await visible(button(page, 'Continue without an account'));
  const empty = await page.evaluate(() => ['burnout', 'burnout.restore', 'burnout.sync'].every(k => localStorage.getItem(k) === null));
  assert.ok(empty, 'Sign out left account data behind');
  assert.equal((await api(page, '/v1/me')).status, 401);
}

async function convergence(open) {
  const email = 'sync@example.org';
  const a = await open();
  await guest(a);
  await start(a);
  await tap(a, /^Log set/);
  await tap(a, /^Log set/);
  await tap(a, 'Finish');
  await tap(a, 'Done');
  await tap(a, 'Food');
  await addFood(a, 'Guest breakfast', 310);
  const initial = await state(a);
  await tap(a, 'You');
  await tap(a, signIn);
  await requestCode(a, email);
  const code = await sentCode(a, email);
  await a.reload();
  await top(a).locator(ui.code).fill(code);
  await introduce(a, 'Test', 'Person');
  await signedIn(a);
  const records = (await api(a, '/v1/sync?since=0&limit=500')).data.records;
  for (const kind of ['food', 'workout']) {
    const row = initial[kind + 's'][0];
    assert.deepEqual(records.find(r => r.kind === kind && r.id === row.id)?.data, row);
  }
  await a.reload();
  await account(a, email);
  await see(a, 'Up to date');
  const b = await open();
  await enter(b, email, true);
  await visible(button(b, 'Log Squat, Last: 10 reps'));
  assert.deepEqual((await state(b)).workouts, initial.workouts);
  await account(b, email);

  // Both devices start from the same revision. Edit different sets of the
  // same workout offline, along with two independent food additions.
  for (const [page, name, index, reps] of [[a, 'Soup', 1, 8], [b, 'Salad', 2, 11]]) {
    await page.context().setOffline(true);
    await tap(page, 'Back');
    await tap(page, 'Train');
    await day(page, 2).click();
    await tap(page, 'Edit set ' + index + ', 10 reps');
    await top(page).getByLabel('Reps', { exact: true }).fill(String(reps));
    await tap(page, 'Save');
    await tap(page, 'Close');
    await tap(page, 'Food');
    await visible(food(page, 'Guest breakfast'));
    await addFood(page, name, 200);
    await account(page, email);
    await tap(page, 'Sync now');
    await see(page, 'Waiting for a connection');
    assert.equal((await state(page)).foods.length, 2);
  }
  for (const page of [a, b]) {
    await page.context().setOffline(false);
    await sync(page);
  }
  await sync(a);
  for (const [page, name, value] of [[a, 'Soup', 240], [b, 'Salad', 180]]) {
    await tap(page, 'Back');
    await tap(page, 'Food');
    for (const meal of ['Guest breakfast', 'Soup', 'Salad']) await visible(food(page, meal));
    await food(page, name).click();
    await top(page).getByLabel(/Calories/).fill(String(value));
    await tap(page, 'Save');
    await account(page, email);
    await sync(page);
  }
  await sync(a);
  const expected = { 'Guest breakfast': 310, Soup: 240, Salad: 180 };
  for (const page of [a, b]) {
    const { workouts, foods: rows } = await state(page);
    assert.deepEqual(workouts[0].sets.map(s => s.reps), [8, 11], 'Offline set edits did not merge');
    assert.equal(rows.length, 3);
    assert.deepEqual(Object.fromEntries(rows.map(f => [f.name, f.nutrition.kcal])), expected);
  }
  const saved = await state(a);
  await tap(a, 'Sign out');
  await see(a, /Everything is saved/);
  await tap(a, 'Sign out');
  await cleared(a);
  await enter(a, email, true);
  const restored = await state(a);
  const order = (x, y) => x.id.localeCompare(y.id);
  for (const key of ['workouts', 'foods', 'exercises', 'animations']) {
    assert.deepEqual(restored[key].sort(order), saved[key].sort(order), key);
  }
  assert.deepEqual(restored.settings, saved.settings);
}

async function isolation(open) {
  const owner = 'owner@example.org', other = 'other@example.org';
  const a = await open();
  await enter(a, owner);
  await tap(a, 'Food');
  await addFood(a, 'Private pudding', 280);
  await account(a, owner);
  await sync(a);
  const b = await open();
  await enter(b, owner, true);
  await tap(b, 'Food');
  await visible(food(b, 'Private pudding'));
  await tap(b, 'You');
  const c = await open();
  await enter(c, other);
  await tap(c, 'Food');
  await see(c, 'Nothing eaten yet');
  const isolated = async () => {
    const { status, data } = await api(c, '/v1/sync?since=0&limit=500');
    assert.equal(status, 200);
    assert.ok(!data.records.some(r => r.kind === 'food'));
  };
  await isolated();
  await tap(a, /^Sign out on all devices/);
  await visible(button(a, signIn));
  assert.equal((await api(b, '/v1/me')).status, 401);
  await b.reload();
  await tap(b, 'You');
  await tap(b, signIn);
  await requestCode(b, other);
  await top(b).locator(ui.code).fill(await sentCode(b, other));
  await visible(button(b, 'Remove it and continue'));
  assert.equal((await state(b)).foods[0].name, 'Private pudding');
  assert.equal((await api(b, '/v1/me')).status, 401);
  await isolated();
  await tap(b, 'Remove it and continue');
  await top(b).locator(ui.code).fill(await sentCode(b, other));
  await signedIn(b);
  assert.equal((await state(b)).foods.length, 0);
  assert.equal((await api(b, '/v1/me')).data.user.email, other);
  await isolated();
}

async function auth(open) {
  const email = 'errors@example.org';
  const a = await open();
  await requestCode(a, email);
  const code = await sentCode(a, email);
  const field = top(a).locator(ui.code);
  async function wrongCode(correct, deletion = false) {
    await field.fill(correct === '00000000' ? '00000001' : '00000000');
    if (deletion) await tap(a, 'Delete my account');
    await see(a, 'That code didn’t work. Check it, or send a new one.');
    assert.equal(await field.inputValue(), '');
  }
  await wrongCode(code);
  const [verification] = await Promise.all([
    a.waitForRequest(r => r.url().endsWith('/v1/auth/verify')),
    field.fill(code),
  ]);
  await introduce(a, 'Test', 'Person');
  await skipPlan(a);
  await signedIn(a);
  const id = (await api(a, '/v1/me')).data.user.id;
  const b = await open();
  const used = await api(b, '/v1/auth/verify', verification.postDataJSON());
  assert.equal(used.status, 422);
  assert.equal(used.data.error.code, 'invalid_code');
  await enter(b, email, true);
  const { user } = (await api(b, '/v1/me')).data;
  assert.equal(user.id, id);
  assert.deepEqual(user.name, { first: 'Test', last: 'Person' });
  await account(a, email);
  await tap(a, 'Delete account');
  await tap(a, 'Email me a code');
  const deletion = await sentCode(a, email);
  await wrongCode(deletion, true);
  await field.fill(deletion);
  await tap(a, 'Delete my account');
  await cleared(a);
  assert.equal((await api(b, '/v1/me')).status, 401);
  await enter(a, email);
  assert.notEqual((await api(a, '/v1/me')).data.user.id, id);
}

// Answered once, known on every device.
async function targets(open) {
  const email = 'targets@example.org';
  const a = await open();
  await requestCode(a, email);
  await top(a).locator(ui.code).fill(await sentCode(a, email));
  await introduce(a, 'Test', 'Person');
  await see(a, 'What’s your goal?');
  await tap(a, 'Continue');
  await see(a, 'About you');
  for (const [name, value] of [['Height', '180'], ['Weight', '80'], ['Birth year', '1996']]) await top(a).getByLabel(name, { exact: true }).fill(value);
  await tap(a, 'Continue');
  await see(a, 'How active are you?');
  await tap(a, 'Continue');
  await tap(a, 'Use targets');
  await signedIn(a);
  await account(a, email);
  await sync(a);
  const { settings } = await state(a);
  assert.ok(settings.kcal_target > 0);
  const b = await open();
  await requestCode(b, email);
  await top(b).locator(ui.code).fill(await sentCode(b, email));
  await visible(button(b, 'Pick another move'));
  await signedIn(b);
  const other = (await state(b)).settings;
  assert.deepEqual(other.body, settings.body);
  assert.equal(other.kcal_target, settings.kcal_target);
}

async function estimates(open) {
  const email = 'estimates@example.org';
  const page = await open();
  await enter(page, email);
  await tap(page, 'Food');
  await openPad(page);
  await ai(page, false).click();
  await see(page, /account doesn’t include/);
  const denied = await api(page, endpoint, { text: 'toast', locale: 'en-GB' });
  assert.equal(denied.status, 402);
  assert.equal(denied.data.error.code, 'entitlement_required');
  execFileSync(process.env.BINARY, ['grant', email, 'estimates'], {
    env: { ...process.env, DATABASE_URL: process.env.ADMIN_URL }, timeout: 15000,
  });
  await page.reload();
  await account(page, email);
  await see(page, '0 of 1 used today');
  await see(page, 'Lifetime Pro');
  await tap(page, 'Back');
  await tap(page, 'Food');
  await openPad(page);
  await ai(page, false).click();
  await visible(ai(page, true));
  await tap(page, 'Daily estimates');
  await see(page, '1 of 1 left today');
  // Nothing may reach the AI service before the person agrees.
  const sent = [];
  page.on('request', r => { if (r.url().endsWith(endpoint)) sent.push(r.postDataJSON()); });
  // Permission given under You must never send what is waiting in the box.
  await top(page).getByLabel('Choose photo').setInputFiles({
    name: 'meal.png', mimeType: 'image/png',
    buffer: Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=', 'base64'),
  });
  await visible(button(page, 'Remove photo'));
  await meal(page).fill('Caption');
  const permission = top(page).getByRole('switch', { name: 'Meal estimates and web search' });
  await foldPad(page);
  await tap(page, 'You');
  await permission.click();
  await tap(page, 'Allow');
  await tap(page, 'Food');
  await openPad(page);
  await visible(button(page, 'Remove photo'));
  await meal(page).fill('Edited caption');
  await page.waitForTimeout(2000);
  assert.equal(sent.length, 0);
  await tap(page, 'Remove photo');
  await foldPad(page);
  await tap(page, 'You');
  await permission.click();
  await tap(page, 'Food');
  await openPad(page);
  await meal(page).fill('Two slices of toast');
  await send(page).click();
  await visible(button(page, 'Allow'));
  assert.equal(sent.length, 0);
  await tap(page, 'Allow');
  // The stand-in service answers with its own short name.
  await visible(button(page, /^Toast, about 200 kilocalories, 6 grams protein/));
  assert.ok((await state(page)).foods[0].detail.startsWith('You wrote:\nTwo slices of toast'));
  assert.deepEqual(sent.map(r => r.web_search), [true]);
  await Promise.all([
    page.waitForResponse(r => r.url().endsWith(endpoint) && r.status() === 429),
    compose(page, 'More toast'),
  ]);
  await see(page, 'Daily estimate limit reached.');
  await see(page, 'More toast');
  assert.deepEqual(sent.map(r => r.text), ['Two slices of toast', 'More toast']);
  assert.equal((await state(page)).foods.length, 1);
  await clean(page);
}

// Run last. Stop only the disposable API started by stack.sh. The static
// application and same-origin proxy stay available for local edits.
async function outage(open) {
  const page = await open();
  await guest(page);
  await tap(page, 'You');
  await tap(page, signIn);
  await visible(button(page, 'Email me a code'));
  const pid = Number(process.env.API_PID);
  assert.ok(Number.isInteger(pid) && pid > 1);
  process.kill(pid, 'SIGTERM');
  await page.waitForFunction(async () => (await fetch('/v1/config')).status === 502);
  await requestCode(page, 'offline@example.org');
  await see(page, /Couldn’t reach Burnout/);
  await top(page).locator(ui.email).clear();
  await tap(page, 'Back');
  await tap(page, 'Food');
  await addFood(page, 'Offline meal', 375);
  assert.equal((await state(page)).foods[0].nutrition.kcal, 375);
}

const server = await proxy((cookies, headers, body) => {
  for (const cookie of cookies) {
    const value = cookie.match(/^__Host-burnout=([^;]+)/)?.[1];
    if (value) tokens.add(value);
  }
  inspect(JSON.stringify(headers), 'API response headers');
  inspect(body, 'API response body');
});
try {
  await suite({ convergence, isolation, auth, targets, estimates, outage }, server.origin, clean);
} finally {
  server.close();
}
assert.deepEqual([...leaks], [], 'Secret exposed to browser JavaScript');
