import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { backup, legacy, migrated } from './legacy.mjs';
import { addFood, button, checkKeyboard, compose, field, food, guest, layout, see, start, state, suite, tap, top, visible } from './web.mjs';
import { day, graph, meal, theme, ui } from './selectors.mjs';
import { gestures, editor } from './touch.mjs';

async function workout(page) {
  await visible(button(page, 'Get started'));
  await layout(page, 'welcome');
  await tap(page, 'Kilograms');
  await tap(page, 'Get started');
  await visible(button(page, 'Start workout'));
  await layout(page, 'empty Train');
  await start(page);
  await tap(page, 'Less, Reps');
  await tap(page, 'Less, Reps');
  await layout(page, 'workout');
  const log = /^Log set\s*8 reps$/;
  await tap(page, log);
  const timer = text => visible(top(page).getByRole('timer').filter({ hasText: text }));
  await timer('1:30');
  await tap(page, 'Add 15 seconds');
  await timer('1:45');
  await layout(page, 'rest');
  // Advance wall time only. Real intervals have to drive the countdown.
  const now = await page.evaluate(() => Date.now());
  await page.clock.setFixedTime(now + 5000);
  await timer('1:40');
  await page.clock.setFixedTime(now + 105000);
  await see(page, 'Ready for the next set');
  await tap(page, log);
  await timer('1:45');
  await tap(page, 'Finish');
  await see(page, 'Workout done.');
  assert.equal((await state(page)).workouts[0].sets.length, 2);
  await tap(page, 'Done');
  await see(page, 'Today counts. See you tomorrow.');
  await top(page).locator(ui.streak).click();
  await tap(page, '1');
  await see(page, 'You can rest one day between workouts.');
  await tap(page, 'Close');
  await day(page, 2).click();
  await tap(page, 'Edit set 2, 8 reps');
  await tap(page, 'Less, Reps');
  await tap(page, 'Save');
  await tap(page, 'Edit set 2, 7 reps');
  await tap(page, 'Delete set');
  await tap(page, 'Yes, delete it');
  await visible(button(page, 'Edit set 1, 8 reps'));
  assert.equal(await button(page, /^Edit set/).count(), 1);
  await tap(page, 'Close');
  await visible(day(page, 1));
  const saved = await state(page);
  assert.deepEqual(saved.workouts[0].sets.map(s => s.reps), [8]);
  assert.equal(saved.exercises.find(x => x.id === 'squat').rest_secs, 105);
}

async function diary(page) {
  await layout(page, 'account welcome');
  await tap(page, 'Create account');
  await see(page, 'Create your account');
  await layout(page, 'create account');
  await tap(page, 'Back');
  await guest(page);
  await tap(page, 'Food');
  await see(page, 'You enter the numbers');
  await layout(page, 'empty diary');
  const composer = meal(page);
  await composer.fill('Porridge');
  await page.evaluate(() => document.documentElement.style.setProperty('--keyboard', '265px'));
  await visible(page.locator(ui.keyboard));
  await layout(page, 'diary with keyboard');
  await checkKeyboard(page);
  assert.ok(await composer.evaluate(el => el === document.activeElement));
  await tap(page, 'Next');
  await page.evaluate(() => document.documentElement.style.setProperty('--keyboard', '0px'));
  await see(page, 'Add food');
  await layout(page, 'manual entry');
  await field(page, 'Protein').fill('8');
  await field(page, 'Carbs').fill('30');
  await field(page, /^Fat/).fill('4');
  await tap(page, 'Add to diary');
  const totals = async (kcal, grams) => {
    await visible(top(page).locator(ui.calories).filter({ hasText: new RegExp('^' + kcal + '$') }));
    assert.deepEqual(await top(page).locator(ui.macros).allTextContents(), grams.map(n => n + ' g'));
  };
  await totals(188, [8, 30, 4]);
  await addFood(page, 'Apple', 80);
  await totals(268, [8, 30, 4]);
  await food(page, 'Apple').click();
  await field(page, 'Calories').fill('90');
  await tap(page, 'Save');
  await totals(278, [8, 30, 4]);
  await food(page, 'Apple').click();
  await tap(page, 'Delete');
  await totals(188, [8, 30, 4]);
  await page.getByRole('status').getByRole('button', { name: 'Undo' }).click();
  await totals(278, [8, 30, 4]);
  await tap(page, 'Day before');
  await see(page, 'Yesterday');
  await totals(0, [0, 0, 0]);
  await addFood(page, 'Dinner', 600);
  await totals(600, [0, 0, 0]);
  await tap(page, 'Day after');
  await totals(278, [8, 30, 4]);
  await tap(page, 'Daily total and targets');
  await field(page, 'Calories').fill('2100');
  await field(page, 'Protein').fill('110');
  await tap(page, 'Save');
  await see(page, 'of 2,100 kcal');
  assert.match(await top(page).innerText(), /of 110 g protein/);
  await layout(page, 'diary with targets');
}

async function estimates(page) {
  await tap(page, 'Food');
  await see(page, 'Estimated for you');
  const working = () => see(page, 'Working it out…');
  await compose(page, 'Grilled wrap');
  await working();
  const wrap = food(page, 'Grilled wrap');
  await visible(wrap);
  assert.match(await wrap.innerText(), /≈\s*471/);
  await wrap.click();
  await see(page, 'What the estimate counted');
  await field(page, 'Calories').fill('490');
  await tap(page, 'Save');
  await visible(wrap);
  assert.doesNotMatch(await wrap.innerText(), /≈/);
  await visible(button(page, /^Grilled wrap, 490 kilocalories/));
  await compose(page, 'stuff');
  await see(page, 'What was in it, and roughly how much?');
  await top(page).getByPlaceholder('Your answer').fill('One large chicken wrap');
  await tap(page, 'Send');
  await working();
  await visible(button(page, /^stuff, about 471/));
  await compose(page, 'fail');
  await see(page, 'Estimates aren’t available right now.');
  await tap(page, 'Try again');
  await working();
  await tap(page, 'Enter it myself');
  await field(page, 'Calories').fill('620');
  await tap(page, 'Add to diary');
  await visible(button(page, /^fail, 620 kilocalories/));
}

async function data(page) {
  await tap(page, 'You');
  await tap(page, 'Export and import');
  await visible(button(page, 'Export'));
}

async function backups(page) {
  await tap(page, 'Get started');
  await tap(page, 'Food');
  await addFood(page, 'Oats', 250);
  await data(page);
  const [download] = await Promise.all([page.waitForEvent('download'), tap(page, 'Export')]);
  const bytes = await readFile(await download.path());
  const file = JSON.parse(bytes);
  assert.equal(file.format, 'burnout-export');
  assert.equal(file.version, 2);
  const before = await state(page);
  for (const key of ['workouts', 'settings', 'foods', 'exercises']) assert.deepEqual(file.data[key], before[key]);
  assert.deepEqual(file.data.animations.map(a => a.id), before.animations.map(a => a.id));
  const upload = async buffer => {
    const [picker] = await Promise.all([page.waitForEvent('filechooser'), tap(page, 'Import a file')]);
    await picker.setFiles({ name: 'burnout.json', mimeType: 'application/json', buffer });
  };
  const damaged = bytes.toString().replace('Oats', 'Nuts');
  assert.notEqual(damaged, bytes.toString());
  await upload(Buffer.from(damaged));
  await visible(page.getByRole('alert').filter({ hasText: 'checksum does not match' }));
  assert.deepEqual(await state(page), before);
  await upload(backup);
  await tap(page, 'Replace everything instead');
  await tap(page, 'Yes, replace everything');
  await visible(page.getByText('Backup imported.'));
  migrated(await state(page));
  await page.reload();
  await see(page, 'Legacy curl');
  await data(page);
  await upload(bytes);
  await tap(page, 'Add to what’s here');
  await visible(page.getByText('Backup imported.'));
  const merged = await state(page);
  assert.deepEqual(merged.foods, before.foods);
  assert.deepEqual(merged.workouts, legacy.workouts);
  assert.deepEqual(merged.exercises, [...legacy.exercises, ...before.exercises]);
  assert.deepEqual(merged.animations.filter(a => !a.starter), legacy.animations);
  assert.deepEqual(merged.animations.map(a => a.id), [...legacy.animations, ...before.animations].map(a => a.id));
  assert.equal(merged.settings.unit, legacy.settings.unit);
}

async function upgrade(page) {
  await page.evaluate(saved => localStorage.setItem('burnout', JSON.stringify(saved)), legacy);
  await page.reload();
  await see(page, 'Legacy curl');
  await tap(page, 'You');
  assert.equal(await button(page, 'Pounds').getAttribute('aria-pressed'), 'true');
  // Browser loads migrate in memory. An ordinary change writes v2 to disk.
  await tap(page, 'Dark');
  await visible(theme(page, 'dark'));
  migrated(await state(page));
  await page.reload();
  await visible(theme(page, 'dark'));
  await see(page, 'Legacy curl');
  await tap(page, 'You');
  await tap(page, 'Light');
  await visible(theme(page, 'light'));
}

async function checkGraph(page) {
  const cells = await graph(page).getByRole('button', { name: /, \d+ sets?$/, disabled: false })
    .evaluateAll((buttons, selector) => {
      // Let Chromium resolve any CSS color syntax, including color-mix and alpha.
      const ctx = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
      return buttons.map(b => {
        const style = getComputedStyle(b.querySelector(selector) || b);
        ctx.clearRect(0, 0, 1, 1);
        ctx.fillStyle = style.backgroundColor;
        ctx.globalAlpha = Number(style.opacity) * Number(getComputedStyle(b).opacity);
        ctx.fillRect(0, 0, 1, 1);
        return [Number(b.ariaLabel.match(/, (\d+) sets?$/)[1]), Array.from(ctx.getImageData(0, 0, 1, 1).data)];
      });
    }, ui.cell);
  const levels = new Map();
  for (const [sets, rgba] of cells) {
    if (!sets) continue;
    const level = sets <= 4 ? 1 : sets <= 9 ? 2 : sets <= 15 ? 3 : 4;
    if (levels.has(level)) assert.deepEqual(rgba, levels.get(level), 'Inconsistent graph intensity');
    levels.set(level, rgba);
  }
  assert.equal(levels.size, 4, 'Demo should exercise every non-empty graph intensity');
  const light = [], alpha = [], hues = [];
  for (const level of [1, 2, 3, 4]) {
    const [r, g, b, opacity] = levels.get(level);
    alpha.push(opacity);
    light.push(0.213 * r + 0.715 * g + 0.072 * b);
    const max = Math.max(r, g, b), range = max - Math.min(r, g, b);
    if (range < 5) continue; // White (including translucent white) has no hue.
    const h = max === r ? (g - b) / range : max === g ? 2 + (b - r) / range : 4 + (r - g) / range;
    hues.push((h * 60 + 360) % 360);
  }
  for (const h of hues) {
    const delta = Math.abs(h - hues[0]);
    assert.ok(Math.min(delta, 360 - delta) < 12, 'Graph should use one hue');
  }
  const rises = values => values.every((v, i) => i === 0 || v > values[i - 1]);
  assert.ok(rises(alpha) || rises(light) || rises(light.reverse()), 'Graph strengths should be ordered');
}

const cases = {
  backups: async open => backups(await open()),
  upgrade: async open => upgrade(await open()),
  estimates: async open => estimates(await open('?demo=1')),
  gestures: async open => gestures(await open('?demo=1', { motion: true })),
  editor: async open => editor(await open('', { motion: true })),
};
for (const [width, height] of [[390, 844], [320, 568]]) {
  const size = { width, height };
  cases['workout-' + width] = async open => workout(await open('', size));
  cases['diary-' + width] = async open => diary(await open('?demo=empty', size));
  cases['moves-' + width] = async open => {
    const page = await open('?demo=1', size);
    await checkGraph(page);
    await page.emulateMedia({ colorScheme: 'dark' });
    await visible(theme(page, 'dark'));
    await checkGraph(page);
    await tap(page, 'You');
    await layout(page, 'You');
    await tap(page, 'Moves');
    await layout(page, 'Moves');
    await tap(page, /^Squat\b/);
    await see(page, 'Adjust the figure');
    await layout(page, 'move detail');
    await tap(page, 'Adjust the figure');
    await visible(button(page, 'Save'));
    await layout(page, 'figure editor');
  };
}
await suite(cases);
