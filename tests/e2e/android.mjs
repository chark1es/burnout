import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { PNG } from 'pngjs';
import {
  adb, attach, back, focus, inApp, input, launch, nativeFind, nativeNodes, nativeTap, out, pid,
  pkg, readData, screenshot, shell, until,
} from './device.mjs';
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
    await page.tap(/^Start my first workout/);
    await page.tap(/^Squat\b/);
    await page.tap(/^Log set/);
    await allowNotifications();
    await page.see(/1 set so far/);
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
  await page.see(/1 set so far/);
  await until('saved Squat set in the log', () => page.evaluate(() => {
    const set = document.querySelector('.sets .line');
    return set?.querySelector('span')?.innerText.trim().replace(/\s+/g, ' ') === '01 Squat' &&
      set.querySelector('b')?.innerText.trim() === '10 reps';
  }));
  assert.deepEqual(active(), saved);
  await until('countdown matching the original deadline', () => page.evaluate(timer => {
    const text = document.querySelector('[role=timer]')?.textContent;
    if (!text) return false;
    const [m, s] = text.split(':').map(Number);
    const left = timer.duration_secs - (Date.now() - timer.started_at_ms) / 1000;
    return left > 0 && Math.abs(m * 60 + s - left) < 2;
  }, saved.timer));
  screenshot('resumed');

  // Force-stop cancels Android alarms. Log again to schedule a fresh reminder.
  await page.tap(/^Log set/);
  await page.see(/2 sets so far/);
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
  await page.see(/Ready for your next set\?/);
  await page.tap(/^Finish$/);
  await page.tap(/^Back to Today/);
  await page.see(/Workout days/);
}

async function navigation(page, originalPid) {
  console.log('Testing Android Back after the system share sheet');
  await page.tap(/^Settings$/);
  await page.tap(/^Export backup/);
  // Export opens ACTION_SEND. Do not select Files or another share target.
  await until('system share sheet', () => /ChooserActivity|ResolverActivity|intentresolver/i.test(focus()));
  screenshot('share-sheet');
  await back();
  await until('Settings after share', inApp);
  await page.see(/Export backup/);
  await page.tap(/^Back$/);
  await page.tap(/^Exercises$/);
  await page.tap(/^Squat\b/);
  await page.tap(/^Edit animation/);
  await page.see(/Add pose/);

  const [x, y, scale] = await page.evaluate(async () => {
    // The WebView is edge-to-edge under gesture and three-button navigation.
    // Let the editor finish scrolling and apply the current system insets.
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    // DOTS in anim-ui/src/edit/stage.rs puts the near hand fifth.
    const hand = document.querySelectorAll('.anim-canvas .anim-dot')[4].getBoundingClientRect();
    return [hand.x + hand.width / 2, hand.y + hand.height / 2, devicePixelRatio];
  });
  const px = value => Math.round(value * scale);
  input('swipe', px(x), px(y), px(x - 15), px(y - 60), 500);
  await until('a recorded drag', () => page.evaluate(() =>
    [...document.querySelectorAll('.anim-toolbar button')].some(b => b.innerText === 'Undo' && !b.disabled)));
  await back();
  await page.see(/Keep editing/);
  assert.ok(inApp());
  await page.evaluate(() => document.querySelector('.anim-confirm').scrollIntoView({ block: 'center' }));
  screenshot('back-guard');
  await back();
  await until('Back dismissed the guard inside the editor', async () => {
    const text = await page.text();
    return text.includes('Add pose') && !text.includes('Keep editing');
  });
  assert.ok(inApp());
  await page.tap(/^Save$/);
  await page.see(/Edit animation/);
  await back();
  await page.see(/Recent/i);
  await back();
  await page.see(/Workout days/);
  await back();
  // Focus changes before the first launcher frame. Wait for visible home-screen
  // content in an idle UIAutomator window before capturing the screenshot.
  await until('drawn launcher after root Back', () => launcher() && nativeNodes().some(node =>
    /launcher/i.test(node.package) && (node.id || node.description || node.text)));
  screenshot('root-back');
  assert.equal(pid(), originalPid, 'Back killed or restarted Burnout');
}

function assertNoCrash() {
  const crash = adb(['logcat', '-b', 'crash', '-d']);
  assert.equal(crash.replace(/^-+ beginning of crash$/gm, '').trim(), '', crash);
  const anrs = adb(['logcat', '-b', 'events', '-d', '-s', 'am_anr:I']);
  assert.ok(!anrs.includes(pkg), anrs);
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
  } finally {
    page.close();
  }
}

function widgets() {
  const host = `${pkg}.plugin.test`;
  adb(['install', '-t', `${process.env.RUNNER_TEMP}/device/widgets.apk`], { timeout: 20000 });
  const report = adb([
    'shell', 'am', 'instrument', '-w', '-r', '-e', 'class', `${pkg}.plugin.WidgetRenderingTest`,
    `${host}/androidx.test.runner.AndroidJUnitRunner`,
  ], { timeout: 40000 });
  writeFileSync(`${out}/widgets.txt`, report);
  console.log(report);
  // am can exit zero for failed assertions and for an empty test suite.
  assert.match(report, /^OK \(2 tests\)\s*$/m);
  assert.match(report, /^INSTRUMENTATION_CODE: -1\s*$/m);
  for (const name of ['13-widgets', 'widgets-empty', 'widgets-done', 'widgets-pending', 'widgets-digits', 'widgets-expired']) {
    const bytes = adb(['exec-out', 'run-as', host, 'cat', `files/${name}.png`], { encoding: 'buffer' });
    PNG.sync.read(bytes);
    writeFileSync(`${out}/${name}.png`, bytes);
  }
}

function checkPixels(bytes) {
  // Ignore system bars. Require both text and a light surface in the app.
  const { width, height, data } = PNG.sync.read(bytes);
  let light = 0, dark = 0;
  for (let y = Math.floor(height * 0.12); y < height * 0.88; y++) {
    for (let x = 0; x < width; x++) {
      const i = (y * width + x) * 4;
      const sum = data[i] + data[i + 1] + data[i + 2];
      if (sum < 300) dark++;
      if (sum > 600) light++;
    }
  }
  assert.ok(dark > width * height * 0.01 && light > width * height * 0.25,
    `Blank welcome screen? ${dark} dark and ${light} light pixels`);
}

async function release() {
  console.log('Checking R8 release without a debug WebView');
  const originalPid = await launch();
  await until('rendered welcome screen', () => inApp() && nativeFind(/Start my first workout/i), 30000);
  checkPixels(screenshot('release-welcome'));
  await nativeTap(/Start my first workout/i);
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
  case 'ota':
    await updates();
    break;
  case 'crashes':
    assertNoCrash();
    break;
  case 'widgets':
    widgets();
    break;
  case 'release':
    await release();
    assertNoCrash();
    break;
  default:
    throw new Error(`Unknown Android check: ${check}`);
}
