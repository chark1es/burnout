import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { PNG } from 'pngjs';
import {
  adb, attach, back, focus, inApp, input, launch, nativeFind, nativeNodes, nativeTap, out, pid,
  pkg, readData, screenshot, shell, until,
} from './device.mjs';
import { ui } from './selectors.mjs';
import { latestCode } from './email.mjs';
import { legacy, migrated } from './legacy.mjs';
import { proxy } from './proxy.mjs';
import { updates } from './ota.mjs';

const active = () => readData('workouts/state.json').active;
const launcher = () => /launcher/i.test(focus());
const permission = /:id\/permission_allow_button$|^Allow$/;

async function allowNotifications() {
  await until('Android notification prompt', () => /permissioncontroller|GrantPermissionsActivity/i.test(focus()), 30000);
  screenshot('notification-permission');
  await nativeTap(permission);
  await until('notification permission granted', () => inApp() &&
    /android.permission.POST_NOTIFICATIONS: granted=true/.test(shell('dumpsys', 'package', pkg)));
}

async function firstSet() {
  console.log('Logging a set and granting notification permission');
  await launch();
  const page = await attach();
  try {
    await page.tap(/^Continue without an account/);
    await page.see(/What’s your goal/);
    await page.tap(/^Skip for now$/);
    await page.tap(/^Log Squat,/);
    await page.tap(/^Log set/);
    await allowNotifications();
    await page.see(/Undo/);
    const saved = await until('persisted rest timer', () => {
      const a = active();
      return a?.timer && a;
    });
    assert.equal(saved.workout.sets.length, 1);
    assert.equal(saved.workout.sets[0].exercise_id, 'squat');
    assert.equal(saved.workout.sets[0].reps, 10);
    assert.equal(saved.timer.duration_secs, 90);
    screenshot('first-set');
    return saved;
  } finally {
    page.close();
  }
}

function reminder() {
  const records = shell('dumpsys', 'notification', '--noredact').split('NotificationRecord(');
  const record = records.find(r => r.split('\n')[0].includes(`pkg=${pkg}`) &&
    r.includes('Rest complete') && r.includes('Ready for your next set?'));
  if (record) writeFileSync(`${out}/reminder.txt`, record);
  return record;
}

async function resume(page, saved) {
  await page.tap(/^Continue workout/);
  await until('saved Squat set in the log', () => page.evaluate(selector =>
    /Squat\s*10 reps\s*Undo/.test(document.querySelector(selector)?.innerText), ui.set));
  assert.deepEqual(active(), saved);
  await until('countdown matching the original deadline', () => page.evaluate(({ timer, selector }) => {
    const text = document.querySelector(selector)?.textContent;
    if (!text) return false;
    const [m, s] = text.split(':').map(Number);
    const left = timer.duration_secs - (Date.now() - timer.started_at_ms) / 1000;
    return left > 0 && Math.abs(m * 60 + s - left) < 2;
  }, { timer: saved.timer, selector: ui.timer }));
  screenshot('resumed');

  // Force-stop cancels Android alarms. Log again to schedule a fresh reminder.
  await page.tap(/^Log set/);
  await until('both logged sets', () => page.evaluate(selector => document.querySelectorAll(selector).length === 2, ui.set));
  // Leave headroom for adb and the system launcher on two-core runners.
  for (let seconds = 75; seconds >= 30; seconds -= 15) {
    await page.tap(/^Subtract 15 seconds/);
    await until(`${seconds}s rest`, () => active().timer.duration_secs === seconds);
  }
  console.log('Waiting for a real rest notification while the launcher has focus');
  input('keyevent', 'HOME');
  await until('home screen', launcher);
  assert.ok(!reminder(), 'notification appeared before the rest elapsed');
  await until('posted Burnout rest notification', reminder, 60000);
  assert.ok(launcher());
  screenshot('background-reminder');
  await launch();
  await page.see(/Ready for the next set/);
  await page.tap(/^Finish$/);
  await page.tap(/^Done$/);
  await page.see(/Pick another move/);
}

async function navigation(page, originalPid) {
  console.log('Testing Android Back after the system share sheet');
  await page.tap(/^You$/);
  await page.tap(/^Export and import/);
  await page.tap(/^Export$/);
  // Export opens ACTION_SEND. Do not select Files or another share target.
  await until('system share sheet', () => /ChooserActivity|ResolverActivity|intentresolver/i.test(focus()));
  screenshot('share-sheet');
  await back();
  await until('Burnout after share', inApp);
  await page.see(/Import a file/);
  await back();
  await page.see(/Updates and about/);
  await back();
  await page.see(/Pick another move/);
  await page.tap(/, 2 sets$/);
  await page.tap(/^Edit set 1,/);
  await page.see(/Delete set/);
  await back();
  await page.see(/Set 2/);
  await back();
  await page.see(/Pick another move/);
  await back();
  // Focus changes before the first launcher frame. Wait for visible home-screen
  // content in an idle UIAutomator window before capturing the screenshot.
  await until('drawn launcher after root Back', () => launcher() && nativeNodes().some(node =>
    /launcher/i.test(node.package) && (node.id || node.description || node.text)));
  screenshot('root-back');
  assert.equal(pid(), originalPid, 'Back killed or restarted Burnout');
}

// The launcher's provider reads tomorrow's count from this snapshot, even
// while Burnout is stopped. Check the real saved data, independent of the
// renderer's synthetic fixtures and without changing the device clock.
async function widgetStreak(workoutDay) {
  const days = await until('widget snapshot for the first workout', () => {
    const xml = shell('run-as', pkg, 'cat', 'shared_prefs/burnout_widget.xml');
    const data = xml.match(/<string name="snapshot">([^<]+)<\/string>/)?.[1];
    if (!data) return;
    const snapshot = JSON.parse(data.replaceAll('&quot;', '"'));
    return snapshot.streak_by_day[workoutDay]?.done && snapshot.streak_by_day;
  });
  for (let i = 0; i <= 4; i++) {
    const key = new Date(Date.parse(workoutDay) + i * 86400000).toISOString().slice(0, 10);
    assert.equal(days[key].n, i <= 3 ? 1 : 0, 'Widget streak on ' + key);
    assert.equal(days[key].done, i === 0, 'Widget workout flag on ' + key);
    assert.equal(days[key].due, i === 3, 'Widget reminder on ' + key);
  }
}

async function workoutAndNavigation() {
  const saved = await firstSet();
  console.log('Force-stopping and resuming the same workout');
  shell('am', 'force-stop', pkg);
  const originalPid = await launch();
  const page = await attach();
  try {
    await resume(page, saved);
    await navigation(page, originalPid);
    await widgetStreak(saved.workout.day);
  } finally {
    page.close();
  }
}

const reset = () => assert.equal(shell('pm', 'clear', pkg), 'Success');

async function fresh(check) {
  reset();
  await launch();
  const page = await attach();
  try {
    await page.tap(/^Continue without an account/);
    await page.see(/What’s your goal/);
    await page.tap(/^Skip for now$/);
    await check(page);
  } finally {
    page.close();
  }
}

async function upgrade() {
  reset();
  // Install an actual v1 state, not an already converted backup. Do this
  // before the first launch so no previous/recovery file can mask a failure.
  const input = JSON.stringify(legacy);
  adb(['shell', '-T', `run-as ${pkg} sh -c 'mkdir -p workouts && cat > workouts/state.json'`], { input });
  await launch();
  const page = await attach();
  try {
    await page.see(/Legacy curl/);
    assert.equal(shell('run-as', pkg, 'cat', 'workouts/state.v1.json'), input);
    migrated(readData('workouts/state.json'));
    await page.tap(/^Moves$/);
    await page.tap(/^Legacy curl/);
    await page.see(/Adjust the figure/);
    screenshot('upgraded');
  } finally {
    page.close();
  }
}

async function keyboard(page) {
  shell('settings', 'put', 'secure', 'show_ime_with_hard_keyboard', '1');
  await page.tap(/^Food$/);
  await page.tap(/^Add food$/);
  await until('Android IME open', () => page.evaluate(() => document.documentElement.classList.contains('kb')));
  input('text', 'Toast');
  await until('focused food field and enabled Next above IME', () => page.evaluate(ui => {
    const text = document.querySelector(ui.meal);
    const send = document.querySelector(ui.send);
    const keyboard = parseFloat(document.documentElement.style.getPropertyValue('--keyboard'));
    return keyboard > 100 && document.activeElement === text && text.value === 'Toast' && !send.disabled &&
      [text, send].every(control => {
        const r = control.getBoundingClientRect();
        const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
        return r.y >= 0 && r.bottom <= innerHeight - keyboard + 1 && control.contains(hit);
      });
  }, ui));
  screenshot('food-ime');
  await back();
  await until('IME dismissed without leaving Food', () => page.evaluate(ui =>
    !document.documentElement.classList.contains('kb') &&
    document.querySelector(ui.tab)?.textContent.trim() === 'Food' &&
    document.querySelector(ui.meal)?.value === 'Toast', ui));
  await page.tap(/^Next$/);
  await page.see(/Add food/);
  await back();
  await until('back on Food with pad closed', () => page.evaluate(ui =>
    !document.querySelector(ui.pad) &&
    !!document.querySelector(ui.addFood) &&
    document.querySelector(ui.tab)?.textContent.trim() === 'Food', ui));
  await back();
  await page.see(/Pick another move/);
}

async function editor(page) {
  await page.tap(/^Moves$/);
  await page.tap(/^Squat\b/);
  await page.tap(/^Adjust the figure/);
  await page.see(/Add pose/);
  const [x, y, scale] = await page.evaluate(async ui => {
    await Promise.allSettled(document.querySelector(ui.layer).getAnimations().map(a => a.finished));
    const canvas = document.querySelector(ui.canvas);
    canvas.scrollIntoView({ block: 'center' });
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const hand = canvas.querySelectorAll(ui.dots)[4].getBoundingClientRect();
    return [hand.x + hand.width / 2, hand.y + hand.height / 2, devicePixelRatio];
  }, ui);
  const px = v => Math.round(v * scale);
  input('swipe', px(x), px(y), px(x - 15), px(y - 60), 500);
  await until('drag recorded by editor', () => page.evaluate(selector =>
    [...document.querySelector(selector).querySelectorAll('button')].some(b =>
      b.innerText.trim() === 'Undo' && !b.disabled), ui.layer));
  await back();
  await page.see(/Discard your changes/);
  await until('visible discard prompt', () => page.evaluate(selector => {
    const box = [...document.querySelectorAll(selector)]
      .find(el => el.innerText.includes('Keep editing'))?.getBoundingClientRect();
    return box?.top >= 0 && box.bottom <= innerHeight + 1;
  }, ui.alert));
  screenshot('back-guard');
  await back();
  await until('Back dismissed only the guard', async () => {
    const text = await page.text();
    return text.includes('Add pose') && !text.includes('Keep editing');
  });
  await page.tap(/^Save$/);
  await page.see(/Adjust the figure/);
  await back();
  await until('Back to Moves', () => page.evaluate(ui =>
    document.querySelector(ui.layer)?.querySelector(ui.tab)?.textContent.trim() === 'Moves', ui));
  await back();
  await page.see(/Pick another move/);
  assert.ok(inApp());
}

async function account() {
  reset();
  const email = 'android@example.org';
  // Start with an existing account. Only the APK signs in as a native client.
  async function provision(path, body) {
    const result = await fetch('http://127.0.0.1:8080/v1/auth/' + path, {
      method: 'POST', headers: { 'Content-Type': 'application/json', 'X-Burnout-Client': 'web' },
      body: JSON.stringify(body), signal: AbortSignal.timeout(10000),
    });
    assert.ok(result.ok, 'Could not provision Android account: ' + result.status);
    return result.json();
  }
  const { challenge } = await provision('code', { email });
  await provision('verify', { challenge, code: await latestCode(email), device: 'CI' });
  shell('settings', 'put', 'secure', 'show_ime_with_hard_keyboard', '1');
  // Forward to the real server. Keep only the disposable login value in
  // runner memory for exact leak checks, never inject it into the WebView.
  let session;
  const relay = await proxy((_cookies, _headers, body) => {
    if (body) session ||= JSON.parse(body).token;
  }, 8082);
  let page;
  try {
    await launch();
    page = await attach();
    const keyboard = () => page.evaluate(() => document.documentElement.classList.contains('kb'));
    await page.tap(/.*/, ui.email);
    await until('keyboard for email', keyboard);
    input('text', email);
    await back();
    await until('keyboard hidden', async () => !await keyboard());
    await page.tap(/^Email me a code$/);
    await page.see(/We sent an 8-digit code to android@example\.org\./);
    await page.tap(/.*/, ui.code);
    await until('keyboard for code', keyboard);
    input('text', await latestCode(email));
    await page.see(/What’s your name\?/);
    await page.tap(/.*/, ui.firstName);
    input('text', 'Robin');
    await back();
    await until('keyboard hidden', async () => !await keyboard());
    await page.tap(/^Continue$/);
    await page.see(/What’s your goal/);
    await page.tap(/^Skip for now$/);
    await page.see(/Pick another move/);
    await until('keyboard hidden', async () => !await keyboard());
    for (let launchNumber = 1; launchNumber <= 2; launchNumber++) {
      await page.tap(/^You$/);
      await page.see(/android@example\.org/);
      await page.see(/Up to date/);
      assert.ok(session?.length === 43, 'No native login response captured');
      const snapshot = await page.evaluate(async () => ({
        plain: JSON.stringify([localStorage, sessionStorage, document.cookie, document.body.innerText]),
        databases: (await indexedDB.databases()).length,
      }));
      assert.equal(snapshot.databases, 0, 'Unexpected WebView database');
      assert.ok(!snapshot.plain.includes(session) && !/Bearer |sk-or-/i.test(snapshot.plain), 'Secret in WebView');
      const logs = adb(['logcat', '-b', 'all', '-d']);
      assert.ok(!logs.includes(session), 'Native session in logcat');
      if (launchNumber === 1) {
        page.close();
        shell('am', 'force-stop', pkg);
        await launch();
        page = await attach();
      }
    }
    screenshot('signed-in');
  } finally {
    relay.close();
    page?.close();
  }
}

function widgets() {
  const host = `${pkg}.plugin.test`;
  adb(['install', '-t', `${process.env.RUNNER_TEMP}/device/widgets.apk`], { timeout: 20000 });
  const report = adb([
    'shell', 'am', 'instrument', '-w', '-r', '-e', 'class',
    `${pkg}.plugin.WidgetRenderingTest,${pkg}.plugin.DeviceTest`,
    `${host}/androidx.test.runner.AndroidJUnitRunner`,
  ], { timeout: 40000 });
  writeFileSync(`${out}/widgets.txt`, report);
  console.log(report);
  // am can exit zero for failed assertions and for an empty test suite.
  assert.match(report, /^OK \(5 tests\)\s*$/m);
  assert.match(report, /^INSTRUMENTATION_CODE: -1\s*$/m);
  const states = ['empty', 'done', 'pending', 'rest', 'due', 'legacy', 'digits', 'expired'];
  for (const name of ['13-widgets', ...states.map(state => 'widgets-' + state)]) {
    const bytes = adb(['exec-out', 'run-as', host, 'cat', `files/${name}.png`], { encoding: 'buffer' });
    PNG.sync.read(bytes);
    writeFileSync(`${out}/${name}.png`, bytes);
  }
}

function checkPixels(bytes) {
  // Exclude the system bars. A uniform splash or blank WebView fails
  // regardless of the chosen theme or accent.
  const { width, height, data } = PNG.sync.read(bytes);
  const shades = new Set();
  for (let y = Math.floor(height * 0.1); y < height * 0.9; y += 2) {
    for (let x = 0; x < width; x += 2) {
      const i = (y * width + x) * 4;
      shades.add(Math.round((data[i] + data[i + 1] + data[i + 2]) / 3));
    }
  }
  assert.ok(shades.size > 20, 'Blank welcome screen');
}

async function release() {
  console.log('Checking R8 release without a debug WebView');
  const originalPid = await launch();
  await until('rendered welcome screen', () => inApp() && nativeFind(/^Get started$/i), 30000);
  checkPixels(screenshot('release-welcome'));
  await nativeTap(/^Get started$/i);
  await nativeTap(/^Skip for now$/i);
  await nativeTap(/^Pick another move$/i);
  await nativeTap(/^Bent-over row\b/i);
  await nativeTap(/^Log set/i);
  // This prompt comes from the Kotlin timerSchedule command. Granting it also
  // exercises the reflected permission callback and Android AlarmManager.
  await allowNotifications();
  await until('scheduled plugin alarm', () => shell('dumpsys', 'alarm').split('\n')
    .some(line => line.includes(pkg) && line.includes('RestReceiver')));
  screenshot('release-rest');
  assert.equal(pid(), originalPid);
  assert.ok(inApp());
  const logs = adb(['logcat', '-d', `--pid=${originalPid}`]);
  assert.doesNotMatch(logs, /ClassNotFound|NoSuchMethod|NoClassDefFoundError/);
}

const check = process.argv[2];
// sys.boot_completed can precede the first usable launcher window.
if (check === 'workout-navigation' || check === 'release') {
  await until('launcher after boot', launcher, 45000);
}
switch (check) {
  case 'workout-navigation':
    await workoutAndNavigation();
    break;
  case 'keyboard':
    await fresh(keyboard);
    break;
  case 'editor':
    await fresh(editor);
    break;
  case 'account':
    await account();
    break;
  case 'upgrade':
    await upgrade();
    break;
  case 'ota':
    await updates();
    break;
  case 'widgets':
    widgets();
    break;
  case 'release':
    await release();
    break;
  default:
    throw new Error(`Unknown Android check: ${check}`);
}
