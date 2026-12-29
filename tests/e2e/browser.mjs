import assert from 'node:assert/strict';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { chromium } from 'playwright-core';

const out = 'artifacts/browser';
const dist = new URL('../../crates/ui/dist/', import.meta.url);
const button = (page, name) => page.getByRole('button', { name, exact: true });
const tap = (page, name) => button(page, name).click();
const visible = locator => locator.waitFor({ state: 'visible' });
const state = page => page.evaluate(() => JSON.parse(localStorage.getItem('burnout')));

async function screen(page, name, marker) {
  await visible(marker);
  await page.evaluate(() => document.fonts.ready);
  const { width } = page.viewportSize();
  console.log(width, name);
  const contentWidth = await page.evaluate(() => document.documentElement.scrollWidth);
  assert.equal(contentWidth, width, `${name} at ${width}px is ${contentWidth}px wide`);
  if (width === 390 && name.endsWith('.png')) {
    await page.screenshot({
      path: `${out}/${name}`, animations: 'disabled', fullPage: name === '12-settings.png',
    });
  }
}

async function workout(page) {
  await tap(page, 'Kilograms · kg');
  await screen(page, '01-first-launch.png', button(page, 'Start my first workout'));
  await tap(page, 'Start my first workout');
  await visible(page.getByText('Pick an exercise'));
  await tap(page, 'Back');
  await screen(page, '02-today-empty.png', page.locator('.hero-number').filter({ hasText: /^0$/ }));
  await tap(page, 'Start workout');
  await page.getByRole('searchbox').fill('squat');
  await screen(page, '03-pick-exercise.png', button(page, /^Squat\b/));
  await tap(page, /^Squat\b/);
  await tap(page, 'Decrease Reps');
  await tap(page, 'Decrease Reps');
  await screen(page, '04-log.png', button(page, /^Log set\s*8 reps$/));
  await tap(page, /^Log set/);
  const timer = page.getByRole('timer');
  await visible(timer.filter({ hasText: '1:30' }));
  await tap(page, 'Add 15 seconds');
  await screen(page, '05-rest-timer.png', timer.filter({ hasText: '1:45' }));

  // Advance wall time only. Real intervals and animation frames still have to run.
  const start = await page.evaluate(() => Date.now());
  await page.clock.setFixedTime(start + 5000);
  await visible(timer.filter({ hasText: '1:40' }));
  await page.clock.setFixedTime(start + 105000);
  await screen(page, 'Rest complete', page.getByText('Ready for your next set?'));
  await tap(page, /^Log set/);
  await visible(timer.filter({ hasText: '1:45' }));
  await visible(page.getByText('2 sets so far'));
  await tap(page, 'Finish');
  await screen(page, '06-finish.png', page.getByText('Workout complete.'));
  assert.equal(await page.locator('.totals strong').first().innerText(), '2');
  await tap(page, 'Back to Today');
  await screen(page, '07-today-streak.png', page.locator('.hero-number').filter({ hasText: /^1$/ }));
  await page.locator('.streak').click();
  await screen(page, 'Streak rule', page.getByRole('heading', { name: 'Your streak', exact: true }));
  await tap(page, '1');
  await visible(page.getByText('You can skip one day between workouts.'));
  await tap(page, 'Done');
  await page.locator('.week button.today[aria-label$=", 2 sets"] i.t1').click();
  await screen(page, '08-day-detail.png', button(page, /^Set 2\s*8 reps\s*Edit$/));
  await tap(page, /^Set 2/);
  await screen(page, 'Edit set', button(page, 'Save changes'));
  await tap(page, 'Decrease Reps');
  await tap(page, 'Save changes');
  await visible(button(page, /^Set 2\s*7 reps\s*Edit$/));
  await tap(page, 'Close');
}

async function editor(page) {
  await tap(page, 'Exercises');
  await page.getByRole('searchbox').fill('squat');
  await screen(page, '09-exercises.png', button(page, /^Squat\b/));
  await tap(page, /^Squat\b/);
  await screen(page, '10-exercise-detail.png', page.locator('.big').filter({ hasText: '8 reps' }));
  await tap(page, 'Edit animation');
  await tap(page, 'Pose 2');
  await tap(page, '+ Add pose');
  await visible(page.getByText('Pose 3 of 3'));

  // DOTS in anim-ui's stage lists the near hand fifth. Use its rendered center.
  const hand = page.locator('.anim-canvas .anim-dot').nth(4);
  await page.locator('.anim-canvas').scrollIntoViewIfNeeded();
  const box = await hand.boundingBox();
  const x = box.x + box.width / 2;
  const y = box.y + box.height / 2;
  const before = await hand.getAttribute('cy');
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x - 15, y - 60, { steps: 8 });
  await page.mouse.up();
  assert.notEqual(await hand.getAttribute('cy'), before, 'hand did not move');
  await screen(page, '11-animation-editor.png', button(page, 'Play'));
  await tap(page, 'Play');
  const preview = page.locator('.anim-stage .anim-player svg');
  await screen(page, 'Playing preview', preview);
  // Sample the actual drawn limbs, excluding toolbar and selection changes.
  const frames = [];
  for (let i = 0; i < 3; i++) {
    const frame = await page.waitForFunction(seen => {
      const paths = document.querySelectorAll('.anim-stage .anim-player svg path');
      const drawing = [...paths].map(path => path.getAttribute('d')).join(' ');
      return drawing.trim() && !seen.includes(drawing) && drawing;
    }, frames, { timeout: 5000 });
    frames.push(await frame.jsonValue());
  }
  await page.goBack();
  await screen(page, 'Discard guard', button(page, 'Keep editing'));
  await page.goBack();
  await button(page, 'Keep editing').waitFor({ state: 'hidden' });
  await visible(page.getByText('Pose 3 of 3'));
  await tap(page, 'Save');
  await visible(button(page, 'Edit animation'));
  const saved = (await state(page)).animations.find(a => !a.starter);
  assert.equal(saved.keyframes.length, 3);
  assert.notDeepEqual(saved.keyframes[1].pose, saved.keyframes[2].pose);
  await page.reload();
  await tap(page, 'Exercises');
  await tap(page, /^Squat\b/);
  await tap(page, 'Edit animation');
  await visible(page.getByText('Pose 1 of 3'));
  await tap(page, 'Cancel');
  await tap(page, 'Back');
  await tap(page, 'Settings');
  await screen(page, '12-settings.png', button(page, 'Export backup'));
  return saved;
}

async function backup(page) {
  const [download] = await Promise.all([page.waitForEvent('download'), tap(page, 'Export backup')]);
  const bytes = await readFile(await download.path());
  const { format, version, data } = JSON.parse(bytes);
  assert.equal(format, 'burnout-export');
  assert.equal(version, 1);
  return { bytes, data };
}

async function merge(page, local, incoming) {
  const upload = async buffer => {
    const [picker] = await Promise.all([page.waitForEvent('filechooser'), tap(page, 'Import backup')]);
    await picker.setFiles({ name: 'burnout.json', mimeType: 'application/json', buffer });
  };
  const before = await state(page);
  // Change one rep count without re-serializing floats or updating the checksum.
  const damaged = incoming.bytes.toString().replace('"reps":8', '"reps":9');
  assert.notEqual(damaged, incoming.bytes.toString());
  await upload(Buffer.from(damaged));
  await screen(page, 'Rejected backup', page.getByRole('alert').filter({ hasText: /checksum does not match/ }));
  assert.deepEqual(await state(page), before);
  assert.deepEqual((await backup(page)).data, local.data);
  await upload(incoming.bytes);
  await screen(page, 'Import preview', button(page, 'Merge backup'));
  await tap(page, 'Merge backup');
  await visible(page.getByText('Backup imported.'));
  await page.reload();
  await visible(page.locator('.week button.today[aria-label$=", 4 sets"]'));
  const result = await state(page);
  assert.deepEqual(result.workouts, [...local.data.workouts, ...incoming.data.workouts]
    .sort((a, b) => a.started_at_ms - b.started_at_ms));
  assert.deepEqual(result.settings, before.settings);
  assert.deepEqual(result.exercises, before.exercises);
  const imported = incoming.saved;
  assert.deepEqual(result.animations.find(a => a.id === imported.id), imported);
}

async function story(browser, width, height, incoming) {
  const page = await browser.newPage({
    viewport: { width, height }, deviceScaleFactor: 2, hasTouch: true, isMobile: true,
    locale: 'en-GB', timezoneId: 'UTC',
  });
  page.setDefaultTimeout(10000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.stack || error.message));
  try {
    // Isolated contexts and real storage across reloads. Serve only the Trunk artifact.
    await page.route('http://localhost/**', route => {
      const path = new URL(route.request().url()).pathname.slice(1) || 'index.html';
      if (path === 'favicon.ico') return route.fulfill({ status: 204 });
      return route.fulfill({ path: new URL(path, dist).pathname });
    });
    await page.clock.setFixedTime(new Date('2026-05-06T12:00:00Z'));
    await page.goto('http://localhost/');
    await workout(page);
    const saved = await editor(page);
    const exported = await backup(page);
    const squat = exported.data.exercises.find(e => e.id === 'squat');
    assert.equal(squat.rest_secs, 105);
    assert.equal(squat.animation_id, saved.id);
    assert.deepEqual((await state(page)).animations.find(a => a.id === saved.id), saved);
    assert.equal(exported.data.animations.find(a => a.id === saved.id).keyframes.length, 3);
    assert.equal(exported.data.workouts.length, 1);
    assert.deepEqual(exported.data.workouts[0].sets.map(s => s.reps), [8, 7]);
    if (incoming) await merge(page, exported, incoming);
    assert.deepEqual(errors, [], 'Uncaught browser errors');
    return { ...exported, saved };
  } catch (error) {
    await writeFile(`${out}/failure.txt`, [error.stack, ...errors].join('\n'));
    await page.screenshot({ path: `${out}/failure-${width}.png` }).catch(console.error);
    throw error;
  } finally {
    await page.close();
  }
}

await mkdir(out, { recursive: true });
const browser = await chromium.launch();
try {
  const first = await story(browser, 390, 844);
  await story(browser, 320, 568, first);
} finally {
  await browser.close();
}
