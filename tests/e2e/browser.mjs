import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { backup, deviceSettings, legacy, migrated } from './legacy.mjs';
import { addFood, button, checkKeyboard, compose, field, food, guest, introduce, layout, see, start, state, suite, tap, top, visible } from './web.mjs';
import { day, meal, send, streak, theme, ui } from './selectors.mjs';
import { gestures, editor } from './touch.mjs';
import { checkGraph, contrast, logLayout } from './layout.mjs';

async function shortcuts(page, colorScheme) {
  await visible(theme(page, colorScheme));
  await contrast(page, 'Welcome');
  await guest(page);
  await contrast(page, 'Train');
  await tap(page, /^Log Squat,/);
  await see(page, 'Rest after each set');
  await contrast(page, 'Workout');
  await tap(page, 'More, Reps');
  await tap(page, /^Log set\s*11 reps$/);
  await visible(button(page, 'Skip'));
  await contrast(page, 'Rest');
  await tap(page, 'Skip');
  await see(page, 'Ready for the next set');
  await tap(page, 'Back');
  await visible(button(page, 'Continue workout'));
  await tap(page, 'Log Squat, Last: 11 reps');
  await tap(page, /^Log set 2\s*11 reps$/);
  await tap(page, 'Undo');
  await visible(button(page, /^Log set 2\s*11 reps$/));
  await tap(page, 'Finish');
  await see(page, 'Workout done.');
  await contrast(page, 'Finish');
  await tap(page, 'Done');
  await visible(day(page, 1));
  await tap(page, 'Log Squat, Last: 11 reps');
  await visible(button(page, /^Log set\s*11 reps$/));
  await tap(page, 'Back');
  await tap(page, 'Food');
  await visible(button(page, 'Set a target'));
  await contrast(page, 'Food');
}

async function workout(page) {
  // Include the space taken by the status bar and home indicator in the
  // available height. Headless Chromium reports zero for all safe-area insets.
  const compact = page.viewportSize().height === 568;
  await page.addStyleTag({ content: `:root {
    --safe-top: ${compact ? 20 : 47}px;
    --safe-bottom: ${compact ? 0 : 34}px;
  }` });
  await visible(button(page, 'Get started'));
  await layout(page, 'welcome');
  await tap(page, 'Get started');
  await visible(button(page, 'Pick another move'));
  await layout(page, 'empty Train');
  await tap(page, 'You');
  await tap(page, 'kg');
  await tap(page, 'Train');
  await start(page);
  const timer = text => visible(top(page).getByRole('timer').filter({ hasText: text }));
  await see(page, 'Rest after each set');
  await timer('1:30');
  await layout(page, 'workout');
  await logLayout(page);
  await button(page, 'More, Weight in kg').click();
  await visible(button(page, /^Log set\s*0\.5 kg × 10$/));
  await button(page, 'Less, Weight in kg').click();
  await button(page, 'Less, Reps').click();
  await button(page, 'Less, Reps').click();
  await button(page, /^Log set\s*8 reps$/).click();
  await see(page, 'Rest');
  await timer('1:30');
  await logLayout(page);
  await tap(page, 'Add 15 seconds');
  await timer('1:45');
  await layout(page, 'rest');
  // Advance wall time only. Real intervals have to drive the countdown.
  const now = await page.evaluate(() => Date.now());
  await page.clock.setFixedTime(now + 5000);
  await timer('1:40');
  await page.clock.setFixedTime(now + 105000);
  await see(page, 'Ready for the next set');
  await tap(page, /^Log set 2\s*8 reps$/);
  await timer('1:45');
  const rows = top(page).getByRole('list', { name: 'Sets so far' }).getByRole('listitem');
  assert.equal(await rows.count(), 2);
  await visible(rows.first().getByRole('button', { name: 'Undo' }));
  assert.equal(await rows.last().getByRole('button').count(), 0);
  await tap(page, 'Finish');
  await see(page, 'Workout done.');
  await see(page, '1:45');
  await layout(page, 'finish');
  assert.equal((await state(page)).workouts[0].sets.length, 2);
  await tap(page, 'Done');
  await see(page, 'Done today');
  await visible(button(page, '1 day streak'));
  await streak(page).click();
  const options = top(page).getByRole('group', { name: 'Rest days between workouts' });
  await visible(options);
  assert.deepEqual(await options.getByRole('button').allTextContents(), ['0', '1', '2']);
  assert.equal(await button(page, '2').getAttribute('aria-pressed'), 'true');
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

async function restDays(page) {
  await tap(page, 'Get started');
  await see(page, 'Start today');
  assert.equal((await state(page)).settings.streak_rest_days, 2);
  const today = await page.evaluate(() => Date.now());
  async function advance(days, message) {
    await page.clock.setFixedTime(today + days * 86400000);
    await see(page, message);
  }
  async function train() {
    await tap(page, /^Log Squat,/);
    await tap(page, /^Log set/);
    await tap(page, 'Finish');
    await tap(page, 'Done');
    await see(page, 'Done today');
  }
  await train();
  await advance(1, 'Resting is fine');
  await advance(3, 'Log a set today');
  await visible(button(page, '1 day streak'));
  await train();
  await visible(button(page, '2 day streak'));
  await advance(5, 'Resting is fine');
  await advance(6, 'Log a set today');
  await advance(7, 'Start today');
  await visible(button(page, '0 day streak'));
}

async function signIn(page) {
  await top(page).getByLabel('Email').fill('sam@example.com');
  await tap(page, 'Email me a code');
  await see(page, 'We sent an 8-digit code to sam@example.com.');
  const countdown = button(page, /^Send a new code in \d+ s$/);
  assert.ok(await countdown.isDisabled());
  await page.clock.setFixedTime(await page.evaluate(() => Date.now() + 31000));
  await tap(page, 'Send a new code');
  await visible(countdown);
  await page.reload();
  const code = top(page).locator(ui.code);
  await code.fill('00000000');
  await see(page, 'That code didn’t work. Check it, or send a new one.');
  assert.equal(await code.inputValue(), '');
  // One box per digit over a single field. A pasted code can hold spaces.
  const digits = top(page).locator(ui.digits);
  assert.equal(await digits.count(), 8);
  await code.click();
  await page.keyboard.type('0a1');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.type('2');
  assert.deepEqual(await digits.allTextContents(), ['0', '1', '2', '', '', '', '', '']);
  await page.keyboard.press('Backspace');
  assert.equal(await code.inputValue(), '01');
  await layout(page, 'code boxes');
  await code.fill('0123 4567');
  await see(page, 'What’s your name?');
  await layout(page, 'name');
  assert.equal(await page.evaluate(() => localStorage.getItem('burnout.pending-code')), null);
  await tap(page, 'Continue');
  await see(page, 'Enter your first name.');
  await introduce(page, '  Sam ', 'Rivera');
  await visible(button(page, 'Pick another move'));
  await tap(page, 'You');
  await tap(page, /^Sam Rivera\s*sam@example\.com/);
  await tap(page, /^Name\s*Sam Rivera$/);
  await top(page).getByLabel('Last name').fill('');
  await page.goBack();
  await see(page, 'Discard your changes?');
  await tap(page, 'Keep editing');
  await tap(page, 'Save');
  await visible(button(page, /^Name\s*Sam$/));
}

async function skipName(page) {
  await top(page).getByLabel('Email').fill('sam@example.com');
  await tap(page, 'Email me a code');
  await top(page).locator(ui.code).fill('01234567');
  await tap(page, 'Skip for now');
  await visible(button(page, 'Pick another move'));
  await tap(page, 'You');
  await tap(page, /^sam@example\.com/);
  await visible(button(page, /^Name\s*Add$/));
}

async function diary(page) {
  await visible(button(page, 'Email me a code'));
  await layout(page, 'account welcome');
  await top(page).getByLabel('Email').fill('sam@example.com');
  await tap(page, 'Email me a code');
  await visible(top(page).locator(ui.code));
  await visible(button(page, 'Continue'));
  await layout(page, 'welcome code');
  await tap(page, 'Use a different email');
  await visible(button(page, 'Email me a code'));
  await guest(page);
  await tap(page, 'Food');
  await visible(button(page, 'Estimate for me'));
  await visible(button(page, 'Next'));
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
  await tap(page, 'Set a target');
  await see(page, 'Your day');
  await field(page, 'Calories').fill('2100');
  await field(page, 'Protein').fill('110');
  await tap(page, 'Save');
  await visible(button(page, '1,822 left'));
  assert.match(await button(page, '278 kilocalories. Daily total and targets').innerText(), /of 2,100 kcal/);
  assert.match(await top(page).innerText(), /of 110 protein/);
  await layout(page, 'diary with targets');
  await tap(page, '1,822 left');
  assert.equal(await field(page, 'Protein').inputValue(), '110');
  await field(page, 'Calories').fill('300');
  await tap(page, 'Save');
  await visible(button(page, '22 left'));
  await tap(page, 'Add Apple again, 90 kilocalories');
  await totals(368, [8, 30, 4]);
  await tap(page, '68 over');
  await see(page, 'Your day');
}

async function journal(page) {
  await tap(page, 'Food');
  const input = meal(page);
  const reading = top(page).locator('.reading');
  const total = async () => Number((await top(page).locator(ui.calories).innerText()).replaceAll(',', ''));
  const initial = await total();
  await input.fill('A small wrap');
  await page.waitForTimeout(500);
  await input.fill('A large wrap');
  await page.waitForTimeout(500);
  assert.equal(await reading.innerText(), '');
  await see(page, 'Working it out…');
  // Replace an in-flight request. The old response may not create a meal.
  // Gboard can keep its final word composing after typing stops.
  const ime = await page.context().newCDPSession(page);
  await input.selectText();
  await ime.send('Input.imeSetComposition', { text: 'Two wraps', selectionStart: 9, selectionEnd: 9 });
  const result = reading.getByRole('button', { name: /^Two wraps, about 471/ });
  await visible(result);
  assert.equal(await input.inputValue(), 'Two wraps');
  assert.ok(await input.evaluate(el => el === document.activeElement));
  assert.equal(await total(), initial + 471);
  assert.deepEqual(await result.locator('span').allTextContents(), ['46', '37', '14']);
  const [editor, values] = await Promise.all([input.boundingBox(), result.boundingBox()]);
  assert.ok(editor.x + editor.width <= values.x && editor.y < values.y + values.height);
  await layout(page, 'inline nutrition');
  await ime.send('Input.insertText', { text: 'Two wraps' });
  await page.waitForTimeout(1000);
  await visible(result);
  await input.clear();
  await see(page, /471 kcal saved/);
  await input.fill('One wrap');
  await visible(reading.getByRole('button', { name: /^One wrap, about 471/ }));
  assert.equal(await total(), initial + 471);
  await input.fill('snack');
  await see(page, 'What was in it, and roughly how much?');
  assert.equal(await input.inputValue(), 'snack');
  await tap(page, 'Enter it myself');
  await tap(page, 'Save');
  await visible(food(page, 'snack'));
  assert.equal(await total(), initial + 471);
  assert.equal(await input.inputValue(), '');
  await input.fill('More wraps');
  await visible(reading.getByRole('button', { name: /^More wraps, about 471/ }));
  await input.fill('Three wraps');
  await tap(page, 'Next line');
  await visible(food(page, 'Three wraps'));
  assert.equal(await input.inputValue(), '');
  assert.equal(await total(), initial + 942);
  await input.fill('Tea');
  await see(page, 'Working it out…');
  await input.press('Enter');
  await visible(food(page, 'Tea'));
  assert.equal(await total(), initial + 1413);
  await input.fill('Do not send');
  await tap(page, 'Day before');
  await page.waitForTimeout(1000);
  assert.equal(await input.inputValue(), '');
  await tap(page, 'Day after');
  assert.equal(await total(), initial + 1413);
  assert.equal(await top(page).getByText('Working it out…').count(), 0);
}

async function estimates(page) {
  await tap(page, 'Food');
  await visible(button(page, 'Enter myself'));
  await tap(page, /^\d+ kilocalories\. Daily total and targets$/);
  await see(page, 'Your day');
  for (const nutrient of ['Fibre', 'Sugar', 'Saturated fat', 'Sodium']) await see(page, nutrient);
  await tap(page, 'Close');
  await tap(page, 'Add a photo');
  await visible(top(page).getByLabel('Take photo'));
  await visible(top(page).getByLabel('Choose photo'));
  await tap(page, 'Add a photo');
  const working = () => see(page, 'Working it out…');
  await meal(page).fill('Grilled wrap');
  await tap(page, 'Add more detail');
  await field(page, 'More detail').fill('Fresh tortilla');
  await send(page).click();
  await working();
  const wrap = food(page, 'Grilled wrap');
  await visible(wrap);
  assert.match(await wrap.innerText(), /≈\s*471/);
  await wrap.click();
  await see(page, 'What the estimate counted');
  await see(page, /Fresh tortilla/);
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
  // Updating an optional nutrient must also refresh the row and its edit form.
  await tap(page, /^stuff, about 471/);
  await tap(page, 'Fibre, sugar, salt…');
  await field(page, 'Sodium').fill('900');
  await tap(page, 'Save');
  await tap(page, /^stuff, 471 kilocalories/);
  await tap(page, 'Fibre, sugar, salt…');
  assert.equal(await field(page, 'Sodium').inputValue(), '900');
  await tap(page, 'Close');
  await compose(page, 'fail');
  await see(page, 'Estimates aren’t available right now.');
  await tap(page, 'Try again');
  await working();
  await tap(page, 'Enter it myself');
  await field(page, 'Calories').fill('620');
  await tap(page, 'Add to diary');
  await visible(button(page, /^fail, 620 kilocalories/));
}

// Nobody should be stuck behind a slow reply, and stopping must not add a meal.
async function patience(page) {
  await tap(page, 'Food');
  const total = () => top(page).locator(ui.calories).innerText();
  const before = await total();
  await compose(page, 'slow roast');
  await see(page, 'Working it out…');
  assert.equal(await button(page, 'Stop').count(), 0);
  const now = await page.evaluate(() => Date.now());
  await page.clock.setFixedTime(now + 9000);
  await see(page, 'Still working it out…');
  await page.clock.setFixedTime(now + 21000);
  await see(page, 'Taking longer than usual…');
  await layout(page, 'slow estimate');
  await visible(button(page, 'Enter it myself'));
  await tap(page, 'Stop');
  await top(page).getByText('slow roast').waitFor({ state: 'detached' });
  assert.equal(await total(), before);
  await meal(page).fill('slow soup');
  await see(page, 'Working it out…');
  await page.clock.setFixedTime(now + 35000);
  await tap(page, 'Stop');
  // The words stay, ready to send again.
  await visible(send(page));
  assert.equal(await meal(page).inputValue(), 'slow soup');
}

// Motion must never hold anyone up: act in the middle of it.
async function motion(page) {
  await tap(page, 'Pick another move');
  await page.goBack();
  await visible(button(page, 'Pick another move'));
  await tap(page, /^Log Squat,/);
  const reps = top(page).getByLabel('Reps', { exact: true });
  await visible(reps);
  await page.waitForTimeout(500);
  const start = Number(await reps.inputValue());
  const box = await button(page, 'More, Reps').boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(900);
  await page.mouse.up();
  const held = Number(await reps.inputValue());
  assert.ok(held > start + 2, 'Holding a stepper should repeat it');
  await page.waitForTimeout(300);
  assert.equal(Number(await reps.inputValue()), held, 'Letting go should stop at once');
  await button(page, 'Less, Reps').click();
  assert.equal(Number(await reps.inputValue()), held - 1);
  await button(page, /^Log set/).click();
  await button(page, /^Log set 2/).click();
  await visible(button(page, /^Log set 3/));
  await tap(page, 'Finish');
  await tap(page, 'Done');
  for (const tab of ['Food', 'You', 'Moves', 'Train']) await button(page, tab).click();
  await visible(button(page, '1 day streak'));
}

// Moments people see once per action. Each used to go wrong on the way out,
// on a second visit, or with a setting that nobody looked at.
async function moments(page) {
  const running = name => page.evaluate(name => document.getAnimations()
    .filter(a => a.animationName === name && a.playState === 'running').length, name);
  await tap(page, /^Log Squat,/);
  await page.waitForTimeout(700);
  for (let set = 1; set <= 5; set++) {
    await button(page, /^Log set/).click();
    await page.waitForTimeout(80);
    assert.equal(await running('fly'), set === 5 ? 14 : 7, 'Burst for set ' + set);
    await page.waitForTimeout(900);
  }
  await page.waitForTimeout(900);
  await tap(page, 'Undo');
  await page.waitForTimeout(80);
  assert.equal(await running('unfold'), 0, 'Undo must not present an old set as new');
  await tap(page, 'Finish');
  await page.waitForTimeout(1500);
  const sets = page.locator('.finish .facts b').first();
  assert.equal(await sets.innerText(), '4');
  await button(page, 'Done').click();
  for (let i = 0; i < 5; i++) {
    if (await sets.count()) assert.equal(await sets.textContent({ timeout: 200 }).catch(() => '4'), '4', 'Totals went back while leaving');
    await page.waitForTimeout(50);
  }
  await page.waitForTimeout(1700);
  await button(page, 'Food').click();
  await page.waitForTimeout(200);
  await button(page, 'Train').click();
  await page.waitForTimeout(120);
  assert.equal(await running('pop'), 0, 'Today’s square fills once, not on every visit');
}

// Nothing may be parked over the page when animations are off.
async function calm(page) {
  for (const tab of ['Moves', 'Train', 'You', 'Food', 'Moves']) {
    await button(page, tab).click();
    for (let i = 0; i < 4; i++) {
      const cover = await page.evaluate(() => {
        const e = document.querySelector('.pane:not([hidden]) .curtain');
        return !!e || getComputedStyle(document.querySelector('.pane:not([hidden])'), '::before').content !== 'none';
      });
      assert.ok(!cover, 'Panel left over ' + tab);
      await page.waitForTimeout(60);
    }
  }
}

async function roomy(page) {
  await tap(page, 'Food');
  await tap(page, 'Add a photo');
  // Being in the document is not enough: a finger has to reach both.
  for (const name of ['Take photo', 'Choose photo']) {
    assert.ok(await top(page).getByLabel(name).evaluate(el => {
      const r = el.getBoundingClientRect();
      return r.left >= 0 && r.right <= innerWidth && el.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
    }), name + ' is out of reach');
  }
  await tap(page, 'Add a photo');
  for (const scale of [130, 150, 200]) {
    await page.evaluate(scale => { document.documentElement.style.fontSize = scale + '%'; }, scale);
    await meal(page).fill('slow roast lamb');
    await see(page, 'Working it out…');
    const width = await meal(page).evaluate(el => el.clientWidth / parseFloat(getComputedStyle(el).fontSize));
    assert.ok(width > 5, 'Only ' + width.toFixed(1) + ' em left for the meal at ' + scale + '%');
    await layout(page, 'loader at ' + scale + '%');
    await meal(page).fill('');
  }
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
  for (const key of ['workouts', 'foods', 'exercises']) assert.deepEqual(file.data[key], before[key]);
  const device = Object.fromEntries(deviceSettings.map(key => [key, before.settings[key]]));
  assert.deepEqual({ ...file.data.settings, ...device }, before.settings);
  for (const key of deviceSettings) assert.ok(!(key in file.data.settings), key + ' belongs to one phone');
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
  migrated(await state(page), device);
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
  assert.equal(await button(page, 'lb').getAttribute('aria-pressed'), 'true');
  assert.equal(await button(page, 'Sun').getAttribute('aria-pressed'), 'true');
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

const cases = {
  'sign-in': async open => signIn(await open('?demo=empty')),
  'skip-name': async open => skipName(await open('?demo=empty')),
  'rest-days': async open => restDays(await open()),
  backups: async open => backups(await open()),
  upgrade: async open => upgrade(await open()),
  journal: async open => journal(await open('?demo=1', {width: 320, height: 568})),
  estimates: async open => estimates(await open('?demo=1')),
  moments: async open => { const page = await open('?demo=empty', { motion: true }); await guest(page); await moments(page); },
  calm: async open => calm(await open('?demo=1')),
  'roomy-390': async open => roomy(await open('?demo=1')),
  'roomy-320': async open => roomy(await open('?demo=1', { width: 320, height: 568 })),
  patience: async open => patience(await open('?demo=1')),
  motion: async open => motion(await open('?demo=empty', { motion: true }).then(async page => { await guest(page); return page; })),
  gestures: async open => gestures(await open('?demo=1', { motion: true })),
  editor: async open => editor(await open('', { motion: true })),
};
for (const [width, height] of [[390, 844], [320, 568]]) {
  const size = { width, height };
  const colorScheme = width === 390 ? 'light' : 'dark';
  cases['shortcuts-' + colorScheme] = async open => shortcuts(await open('?demo=empty', { ...size, colorScheme }), colorScheme);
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
    await visible(button(page, /^Leg extension\b/).locator(ui.tileIcon));
    await tap(page, /^Squat\b/);
    await see(page, 'Adjust the figure');
    await layout(page, 'move detail');
    await tap(page, 'Adjust the figure');
    await visible(button(page, 'Save'));
    await layout(page, 'figure editor');
  };
}
await suite(cases);
