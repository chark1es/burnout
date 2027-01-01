import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { backup, deviceSettings, legacy, migrated } from './legacy.mjs';
import { addFood, begin, button, checkKeyboard, compose, field, food, guest, introduce, layout, see, skipPlan, start, state, suite, tap, top, visible } from './web.mjs';
import { ai, day, meal, send, streak, theme, ui } from './selectors.mjs';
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
  await visible(button(page, 'Get started'));
  await layout(page, 'welcome');
  await begin(page);
  await visible(button(page, 'Pick another move'));
  await layout(page, 'empty Train');
  await tap(page, 'You');
  await top(page).getByRole('group', { name: 'Weight unit' }).getByRole('button', { name: 'kg' }).click();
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
  await begin(page);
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
  await skipPlan(page);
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
  await skipPlan(page);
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
  await visible(ai(page, false));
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
  assert.match(await top(page).innerText(), /of 110 g protein/);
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

// Meals as they leave the page. Only the rough location can be refused.
async function watchMeals(page) {
  await page.evaluate(() => {
    window.sent = []; window.places = [];
    const browser = BurnoutPlatform.browser.bind(BurnoutPlatform);
    BurnoutPlatform.browser = (command, args) => {
      if (command === 'account_request' && args.includes('/nutrition/estimate')) sent.push(JSON.parse(args).body);
      if (command === 'plugin:burnout|location_read') {
        places.push(JSON.parse(args).ask);
        if (window.refuse) return Promise.resolve('{"status":"denied"}');
      }
      if (command === 'account_request' && window.title) return browser(command, args).then(text => {
        const reply = JSON.parse(text);
        reply.body.estimate.name = window.title;
        return JSON.stringify(reply);
      });
      return browser(command, args);
    };
  });
  return () => page.evaluate(() => window.sent);
}

// Nothing is worked out until the meal is sent, however long someone pauses.
async function journal(page) {
  const sent = await watchMeals(page);
  await tap(page, 'Food');
  const input = meal(page);
  const total = async () => Number((await top(page).locator(ui.calories).innerText()).replaceAll(',', ''));
  const quiet = async () => {
    await page.waitForTimeout(2500);
    assert.deepEqual(await sent(), []);
    assert.equal(await top(page).getByText('Working it out…').count(), 0);
  };
  const initial = await total();
  await input.pressSequentially('Two wraps');
  await tap(page, 'Add more detail');
  await field(page, 'More detail').fill('Large');
  await quiet();
  assert.equal(await total(), initial);
  // Picking another day keeps the words and still sends nothing.
  await tap(page, 'Day before');
  await tap(page, 'Day after');
  await tap(page, 'You');
  await tap(page, 'Food');
  await quiet();
  assert.equal(await input.inputValue(), 'Two wraps');
  // The bar opens into a pad with lines to write on, clear of the keyboard.
  const height = () => input.evaluate(el => el.closest('form').offsetHeight);
  const bar = await height();
  await input.focus();
  assert.ok(await height() > bar + 80, 'The pad did not open');
  await page.evaluate(() => document.documentElement.style.setProperty('--keyboard', '265px'));
  assert.ok(await height() > bar + 40, 'More detail left no room for the pad');
  await checkKeyboard(page);
  await layout(page, 'pad with keyboard');
  // The keyboard's own key starts a line. Only the arrow sends.
  await input.press('End');
  await input.press('Enter');
  await input.pressSequentially('Tea');
  assert.equal(await input.inputValue(), 'Two wraps\nTea');
  await quiet();
  await input.fill('x'.repeat(390));
  await see(page, '10 left');
  await input.fill('Two wraps');
  assert.equal(await top(page).getByText(/ left$/).filter({ hasNotText: 'kcal' }).and(top(page).locator('.room')).count(), 0);
  await send(page).click();
  await page.evaluate(() => document.documentElement.style.setProperty('--keyboard', '0px'));
  // It folds away at once, and the meal waits in the diary.
  await see(page, 'Working it out…');
  assert.equal(await input.inputValue(), '');
  assert.ok(await input.evaluate(el => el !== document.activeElement));
  assert.equal(await height(), bar);
  await layout(page, 'waiting meal');
  const wraps = food(page, 'Two wraps');
  await visible(wraps);
  assert.deepEqual((await sent()).map(r => [r.text, r.detail]), [['Two wraps', 'Large']]);
  assert.equal(await total(), initial + 471);
  assert.deepEqual(await wraps.locator('.grams span').allTextContents(), ['46 g protein', '37 g carbs', '14 g fat']);
  await layout(page, 'nutrition');
  // Lines on the pad become one line in the diary.
  await compose(page, 'Eggs\nToast');
  await visible(food(page, 'Eggs, Toast'));
  await tap(page, /^Eggs, Toast,/);
  await tap(page, 'Delete');
  // A second meal does not wait for the first.
  await compose(page, 'Tea');
  await compose(page, 'Toast');
  await visible(food(page, 'Tea'));
  await visible(food(page, 'Toast'));
  assert.equal(await total(), initial + 1413);
  await compose(page, 'snack');
  await see(page, 'What was in it, and roughly how much?');
  await tap(page, 'Enter it myself');
  await tap(page, 'Add to diary');
  await visible(food(page, 'snack'));
  assert.equal(await total(), initial + 1413);
  assert.equal((await sent()).length, 5);
}

// The words with a photo often say how much, and only the photo says of what.
async function photos(page) {
  const sent = await watchMeals(page);
  await tap(page, 'Food');
  await tap(page, 'Add a photo');
  await top(page).getByLabel('Choose photo').setInputFiles({
    name: 'meal.png', mimeType: 'image/png',
    buffer: Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=', 'base64'),
  });
  await visible(button(page, 'Remove photo'));
  assert.deepEqual(await sent(), []);
  await page.evaluate(() => { window.title = 'Pepperoni pizza'; });
  await compose(page, 'half of it');
  await visible(food(page, 'Pepperoni pizza'));
  const [body, ...more] = await sent();
  assert.equal(more.length, 0);
  assert.match(body.image, /^data:image\/jpeg;base64,/);
  assert.equal(await button(page, 'Remove photo').count(), 0);
  await food(page, 'Pepperoni pizza').click();
  await see(page, /You wrote: half of it/);
}

async function estimates(page) {
  await tap(page, 'Food');
  await visible(ai(page, true));
  // Folded until asked for, then it follows each estimate.
  const left = n => see(page, `${n} of 20 left today`);
  const panel = top(page).locator('.composer');
  const before = (await panel.boundingBox()).height;
  await tap(page, 'Daily estimates');
  await left(17);
  // It opens in place, without taking any room from the diary.
  assert.equal((await panel.boundingBox()).height, before);
  await layout(page, 'estimate limits');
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
  await left(16);
  await tap(page, '16 of 20 left today');
  await visible(button(page, 'Daily estimates'));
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
  // The diary shows a shortened name.
  await tap(page, /^Stuff, about 471/);
  await tap(page, 'Fibre, sugar, salt…');
  await field(page, 'Sodium').fill('900');
  await tap(page, 'Save');
  await tap(page, /^Stuff, 471 kilocalories/);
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
  // Too long for a name: say so and keep every word.
  await meal(page).fill('a'.repeat(236));
  await ai(page, true).click();
  await visible(ai(page, false));
  assert.equal(await button(page, 'Daily estimates').count(), 0);
  await send(page).click();
  await visible(page.getByRole('alert').filter({ hasText: 'Shorten this to 200 characters' }));
  assert.equal((await meal(page).inputValue()).length, 236);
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
  // The words return to the pad, ready to change and send again.
  await top(page).getByText('slow roast').waitFor({ state: 'detached' });
  assert.equal(await meal(page).inputValue(), 'slow roast');
  assert.equal(await total(), before);
  await send(page).click();
  await see(page, 'Working it out…');
  await meal(page).fill('Next meal');
  await page.clock.setFixedTime(now + 42000);
  // The pad is taken this time, so the meal waits where it is.
  await tap(page, 'Stop');
  await see(page, 'Stopped.');
  await visible(button(page, 'Try again'));
  assert.equal(await meal(page).inputValue(), 'Next meal');
  assert.equal(await total(), before);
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
  for (const tab of ['Food', 'Activity', 'You', 'Moves', 'Train']) await button(page, tab).click();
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

// Tabs move as one strip, whichever way they lie and however fast people tap.
async function slides(page) {
  const track = (name, frames) => page.evaluate(async ([name, frames]) => {
    const tab = [...document.querySelectorAll('nav.tabs button')].find(b => b.textContent.trim() === name);
    const out = document.querySelector('.pane:not([hidden])'), tide = document.querySelector('.tide');
    const below = pane => [...pane.querySelector('.col').children].find(e => !e.matches('.strip,.hero'));
    const foot = pane => pane.querySelector('.hero')?.getBoundingClientRect().bottom ?? 0;
    const shown = tide.classList.contains('on');
    const before = shown ? tide.getBoundingClientRect().bottom : foot(out);
    tab.click();
    const seen = [];
    for (let i = 0; i < frames; i++) {
      await new Promise(requestAnimationFrame);
      if (!i) continue;
      const into = document.querySelector('.pane:not([hidden])');
      if (!tide.classList.contains('on')) continue;
      if (out.ariaHidden !== 'true') throw Error('A screen reader still finds the tab being left');
      seen.push({
        foot: tide.getBoundingClientRect().bottom, to: foot(into), left: tide.getBoundingClientRect().left,
        gap: below(into).getBoundingClientRect().top - tide.getBoundingClientRect().bottom,
      });
    }
    return { before, seen };
  }, [name, frames]);
  const flows = ({ before, seen }, name) => {
    assert.ok(seen.length > 2, name + ' did not move');
    const to = seen[0].to, way = Math.sign(to - before);
    assert.ok(way, name + ' has a panel of the same height');
    assert.ok(way * (seen.at(-1).foot - before) > 4, name + ' stood still');
    for (const [i, f] of seen.entries()) {
      // One panel, going one way, and never past where it is headed.
      if (i) assert.ok(way * (f.foot - seen[i - 1].foot) > -0.5, name + ' went back and forth');
      assert.ok(way * (to - f.foot) > -1.5 && way * (f.foot - before) > -1.5, name + ' jumped: ' + JSON.stringify([before, f]));
      assert.ok(Math.abs(f.left) < 0.5, name + ' moved sideways: ' + f.left);
      // What lies below never comes apart from the foot of the panel.
      assert.ok(Math.abs(f.gap - seen[0].gap) < 1.5, name + ' came apart: ' + JSON.stringify([seen[0], f]));
    }
  };
  const settled = async name => {
    await page.waitForTimeout(700);
    assert.equal(await page.locator('.pane.sliding,.tide.on').count(), 0, name + ' never settled');
    assert.ok(await page.evaluate(() => [...document.querySelectorAll('.pane > .col, .pane > .col > *')].every(e =>
      !e.playing && getComputedStyle(e).opacity === '1' && getComputedStyle(e).clipPath === 'none')), name + ' left something behind');
  };
  // Growing, shrinking, away altogether and back.
  for (const name of ['Food', 'You', 'Activity', 'Train', 'Moves', 'Food']) {
    flows(await track(name, 14), name);
    await settled(name);
  }
  // Changing one's mind halfway turns around from where the panel is.
  const there = await track('You', 8);
  const last = there.seen.at(-1).foot;
  assert.ok(last > 2 && last < there.before - 2, 'Not halfway: ' + last);
  const back = await track('Food', 8);
  assert.ok(Math.abs(back.before - last) < 80 && Math.abs(back.seen[0].foot - back.before) < 80, 'Jumped from ' + last + ' to ' + back.seen[0].foot);
  // The panel moves on for the frame before the tap takes effect.
  flows({ before: back.seen[0].foot, seen: back.seen }, 'Turning back');
  await settled('Turning back');
  await visible(meal(page));
  // A page left at its end is still there when it comes back.
  await button(page, 'Activity').click();
  await settled('Activity');
  const pane = top(page).locator(ui.pane);
  const end = await pane.evaluate(el => { el.scrollTop = 1e6; return el.scrollTop; });
  assert.ok(end > 100, 'Activity is too short to scroll');
  await button(page, 'You').click();
  await settled('You');
  assert.ok(await page.evaluate(async end => {
    [...document.querySelectorAll('nav.tabs button')].find(b => b.textContent.trim() === 'Activity').click();
    for (let i = 0; i < 20; i++) {
      await new Promise(requestAnimationFrame);
      if (Math.abs(document.querySelector('.pane:not([hidden])').scrollTop - end) > 1) return false;
    }
    return true;
  }, end), 'The page scrolled while it moved');
  await settled('Activity again');
}

// The bar grows into a pad and shrinks back, rather than changing at once.
async function unfold(page) {
  await tap(page, 'Food');
  await page.waitForTimeout(700);
  const heights = act => page.evaluate(async act => {
    const box = document.querySelector('.composer textarea'), form = box.closest('form'), seen = [form.offsetHeight];
    box[act]();
    for (let i = 0; i < 40; i++) { await new Promise(requestAnimationFrame); seen.push(form.offsetHeight); }
    return seen;
  }, act);
  const grown = await heights('focus'), [bar, pad] = [grown[0], grown.at(-1)];
  assert.ok(pad > bar + 80, 'The pad did not open');
  assert.ok(new Set(grown.filter(h => h > bar + 2 && h < pad - 2)).size > 3, 'The pad snapped open: ' + grown);
  const folded = await heights('blur');
  assert.equal(folded.at(-1), bar);
  assert.ok(new Set(folded.filter(h => h > bar + 2 && h < pad - 2)).size > 3, 'The pad snapped shut: ' + folded);
}

// Buttons work at the first tap while the pad is open, though it folds.
async function firstTap(page) {
  await tap(page, 'Food');
  const pad = meal(page), form = pad.locator('xpath=ancestor::form');
  const bar = await form.evaluate(el => el.offsetHeight);
  // From the bar, the camera button neither unfolds the pad nor moves the rest.
  await button(page, 'Add a photo').click({ delay: 100 });
  assert.equal(await form.evaluate(el => el.offsetHeight), bar);
  const first = page.waitForEvent('filechooser');
  await top(page).locator('label.file').filter({ hasText: 'Choose photo' }).click({ delay: 100 });
  await first;
  await button(page, 'Add a photo').click();
  await pad.click();
  await food(page, 'Greek yoghurt, honey').click({ delay: 100 });
  await see(page, 'Edit food');
  await tap(page, 'Close');
  await pad.click();
  await button(page, 'Add a photo').click({ delay: 100 });
  const chosen = page.waitForEvent('filechooser');
  await top(page).locator('label.file').filter({ hasText: 'Choose photo' }).click({ delay: 100 });
  await chosen;
  await button(page, 'Add a photo').click();
  // Engines that cannot size a text box to its words measure it instead.
  await page.addInitScript(() => {
    const supports = CSS.supports.bind(CSS);
    CSS.supports = (...query) => query[0] !== 'field-sizing' && supports(...query);
    addEventListener('DOMContentLoaded', () => {
      const style = document.createElement('style');
      style.textContent = '.composer textarea { field-sizing: fixed !important; }';
      document.head.append(style);
    });
  });
  await page.reload();
  await tap(page, 'Food');
  await pad.fill('2 eggs');
  await page.waitForTimeout(50);
  assert.ok(await form.evaluate(el => el.offsetHeight) > bar + 80);
  await pad.blur();
  await page.waitForFunction(bar => document.querySelector('.composer form').offsetHeight === bar, bar);
  await pad.fill(Array(12).fill('Chicken').join('\n'));
  await layout(page, 'long text without field-sizing');
}

// Nothing may be parked over the page when animations are off.
async function calm(page) {
  for (const tab of ['Moves', 'Train', 'Activity', 'Food', 'You', 'Food', 'Moves']) {
    await button(page, tab).click();
    for (let i = 0; i < 4; i++) {
      const cover = await page.evaluate(() => {
        const e = document.querySelector('.pane.sliding,.tide.on');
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
    const width = await meal(page).evaluate(el => el.clientWidth / parseFloat(getComputedStyle(el).fontSize));
    assert.ok(width > 5, 'Only ' + width.toFixed(1) + ' em left for the meal at ' + scale + '%');
    await layout(page, 'composer at ' + scale + '%');
    await send(page).click();
    await see(page, 'Working it out…');
    await layout(page, 'loader at ' + scale + '%');
  }
}

async function data(page) {
  await tap(page, 'You');
  await tap(page, 'Export and import');
  await visible(button(page, 'Export'));
}

async function backups(page) {
  await begin(page);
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

const label = (page, name) => top(page).getByLabel(name, { exact: true });
const choice = (page, name) => top(page).getByRole('radio', { name }).click();

// New people answer three questions and get targets they can take or leave.
async function plan(page) {
  await tap(page, 'Get started');
  await see(page, 'What’s your goal?');
  await layout(page, 'goal');
  await choice(page, /^Lose weight/);
  await tap(page, 'Continue');
  await see(page, 'About you');
  await layout(page, 'about you');
  await tap(page, 'Continue');
  await see(page, 'Check your height.');
  // An untouched ruler is not an answer. A moved one is.
  assert.equal(await label(page, 'Height').inputValue(), '');
  const tape = top(page).locator('.tape').first();
  await tape.hover();
  await page.mouse.wheel(80, 0);
  await page.waitForFunction(() => document.querySelector('.layer:not(.covered):not(.leaving) [aria-label=Height]').value === '180');
  await label(page, 'Weight').fill('80.2');
  await page.waitForTimeout(200);
  assert.equal(await label(page, 'Weight').inputValue(), '80.2', 'The ruler must not round a typed weight');
  await label(page, 'Weight').fill('80');
  await label(page, 'Birth year').fill('2015');
  await tap(page, 'Continue');
  await see(page, 'Enter the year you were born, like 1995.');
  await label(page, 'Birth year').fill('1996');
  await tap(page, 'Male');
  // Other units show the same body and must not move it.
  await tap(page, 'lb, ft');
  assert.deepEqual(await Promise.all(['Weight', 'Height', 'Inches'].map(n => label(page, n).inputValue())), ['176.4', '5', '11']);
  await layout(page, 'about you in pounds');
  await tap(page, 'kg, cm');
  await tap(page, 'Continue');
  await see(page, 'How active are you?');
  await layout(page, 'activity question');
  await choice(page, /^Active/);
  await tap(page, 'Continue');
  const shown = kcal => visible(top(page).locator(ui.calories).filter({ hasText: new RegExp('^' + kcal + '$') }));
  await shown('2,250');
  await see(page, 'At this pace you’d lose about 0.5 kg a week.');
  await contrast(page, 'Plan');
  await layout(page, 'plan');
  // Going back keeps the answers.
  await tap(page, 'Back');
  await see(page, 'How active are you?');
  assert.equal(await top(page).getByRole('radio', { name: /^Active/ }).getAttribute('aria-checked'), 'true');
  await tap(page, 'Continue');
  await tap(page, 'Use targets');
  await visible(button(page, 'Pick another move'));
  let saved = await state(page);
  assert.equal(saved.settings.kcal_target, 2250);
  assert.equal(saved.settings.protein_target_mg, 160000);
  assert.equal(saved.settings.body.goal, 'lose');
  assert.deepEqual(saved.settings.body.weights, { '2026-12-29': 80000 });
  await tap(page, 'Food');
  await visible(button(page, '2,250 left'));
  await tap(page, 'Activity');
  await see(page, 'Log a set on Train to fill this in');
  await contrast(page, 'Empty activity');
  await layout(page, 'empty activity');
  // A new weight offers new targets, and only changes them when asked.
  await page.clock.setFixedTime(await page.evaluate(() => Date.now() + 86400000));
  // The app notices a new day on its next tick.
  await page.waitForTimeout(700);
  await tap(page, 'Log weight');
  await field(page, 'Weight today').fill('70');
  await tap(page, 'Save');
  await visible(page.getByText(/^Your suggested target is now/));
  assert.equal((await state(page)).settings.kcal_target, 2250);
  await page.getByRole('button', { name: 'Use it' }).click();
  await page.waitForFunction(() => JSON.parse(localStorage.burnout).settings.kcal_target < 2250);
  await visible(top(page).getByRole('slider', { name: 'Weight over time' }));
  // Later the same answers open as a summary, one question at a time.
  await tap(page, 'You');
  await tap(page, 'Body and goal');
  await visible(button(page, /^Body\s*180 cm, 70 kg$/));
  await layout(page, 'plan summary');
  // Every screen takes its units from You.
  await page.goBack();
  const units = name => top(page).getByRole('group', { name });
  await units('Weight unit').getByRole('button', { name: 'lb' }).click();
  assert.equal(await units('Height unit').getByRole('button', { name: 'cm' }).getAttribute('aria-pressed'), 'true', 'Height has its own unit');
  await units('Height unit').getByRole('button', { name: 'ft' }).click();
  await tap(page, 'Body and goal');
  await tap(page, /^Body\s*5′ 11″, 154\.3 lb$/);
  assert.equal(await label(page, 'Inches').inputValue(), '11');
  assert.equal(await top(page).getByRole('group', { name: 'Units' }).count(), 0, 'Units are set under You');
  await layout(page, 'body in feet and pounds');
  await tap(page, 'Done');
  await tap(page, /^Goal\s*Lose weight$/);
  await choice(page, /^Build muscle/);
  await tap(page, 'Done');
  await visible(button(page, /^Goal\s*Build muscle$/));
  await page.goBack();
  await see(page, 'Discard your changes?');
  await tap(page, 'Keep editing');
  const target = (await state(page)).settings.kcal_target;
  await tap(page, 'Save without changing targets');
  await visible(button(page, /^Body and goal/));
  saved = await state(page);
  assert.equal(saved.settings.body.goal, 'gain');
  assert.equal(saved.settings.kcal_target, target);
}

async function activity(page) {
  await tap(page, 'Activity');
  const headline = top(page).locator('.headline').first();
  const period = async name => {
    await tap(page, /^Choose what to show, /);
    await see(page, 'On this page');
    await layout(page, 'activity filter');
    await tap(page, name);
    await tap(page, 'Done');
    await visible(button(page, 'Choose what to show, ' + name));
  };
  for (const [name, bars] of [['Week', 7], ['3 months', 13], ['Month', 30]]) {
    await period(name);
    await page.waitForFunction(n => document.querySelector('.pane:not([hidden]) .bars')?.children.length === n, bars);
    await layout(page, 'activity over ' + name);
    // Dates under a chart may never run into each other.
    const overlaps = await top(page).locator('.when').evaluateAll(axes => axes.flatMap(axis => {
      const boxes = [...axis.children].map(c => c.getBoundingClientRect());
      return boxes.slice(1).filter((b, i) => b.left < boxes[i].right + 2).map(b => b.left);
    }));
    assert.deepEqual(overlaps, [], 'Crowded dates over ' + name);
  }
  await contrast(page, 'Activity');
  // Every value can be reached by finger, by keyboard and as text.
  const chart = top(page).getByRole('slider', { name: 'Sets over time' });
  await see(page, /^sets on \d+ days$/);
  assert.equal(await chart.getAttribute('aria-valuetext'), 'Sets over time');
  await chart.focus();
  await page.keyboard.press('ArrowRight');
  assert.equal(await chart.getAttribute('aria-valuetext'), 'Today so far: nothing logged, 90 in total');
  await page.keyboard.press('ArrowLeft');
  assert.equal(await chart.getAttribute('aria-valuetext'), 'Mon, 28 Dec: 11 sets, 90 in total');
  assert.match(await headline.innerText(), /^90\s*sets · Mon, 28 Dec \(\+11\)$/);
  const box = await chart.boundingBox();
  await page.mouse.move(box.x + box.width * 0.99, box.y + 40);
  assert.equal(await chart.getAttribute('aria-valuetext'), 'Today so far: nothing logged, 90 in total');
  await page.mouse.move(box.x + 20, box.y - 60);
  await see(page, /^sets on \d+ days$/);
  // The line only climbs, and ends where the headline says.
  const line = await top(page).locator('.climb .over').evaluate(el => {
    const at = Array.from({ length: 200 }, (_, i) => el.getPointAtLength(el.getTotalLength() * i / 199).y);
    return { climbs: at.every((y, i) => !i || y <= at[i - 1] + 0.01), end: at.at(-1) };
  });
  assert.ok(line.climbs && Math.abs(line.end - 10) < 0.2, 'Line ends at ' + line.end);
  assert.match(await top(page).getByRole('region', { name: 'Highlights' }).innerText(), /^23,747\s*kg lifted \+30%\s*3 h 22\s*training\s*6\s*new bests\s*11\s*day streak$/);
  const columns = await top(page).locator('.trio > *').evaluateAll(all => all.map(el => Math.round(el.getBoundingClientRect().width)));
  assert.ok(columns.length === 3 && Math.max(...columns) - Math.min(...columns) <= 1, 'Uneven stats: ' + columns);
  await visible(top(page).getByRole('slider', { name: 'Calories per day' }));
  await visible(top(page).getByRole('slider', { name: 'Weight over time' }));
  await tap(page, 'See all numbers');
  await visible(top(page).getByRole('row', { name: /^Mon, 28 Dec 11 1,441 83/ }));
  await layout(page, 'all numbers');
  await tap(page, 'Close');
  await tap(page, 'Log weight');
  await layout(page, 'weight');
  await tap(page, 'Remove Sun, 27 Dec');
  await button(page, 'Remove Sun, 27 Dec').waitFor({ state: 'detached' });
  await tap(page, 'Close');
  // One weigh-in is not a trend.
  await period('Week');
  await top(page).getByRole('slider', { name: 'Weight over time' }).waitFor({ state: 'detached' });
  // Put a part away, and bring it back.
  await visible(top(page).getByRole('slider', { name: 'Calories per day' }));
  for (const state of ['detached', 'visible']) {
    await tap(page, /^Choose what to show, /);
    await tap(page, 'Calories');
    await tap(page, 'Done');
    await top(page).getByRole('slider', { name: 'Calories per day' }).waitFor({ state });
  }
}

// What people do most has to be near the thumb, whatever the scroll position.
async function reach(page) {
  const low = async (control, name) => {
    await visible(control);
    const y = await control.evaluate(el => { const r = el.getBoundingClientRect(); return (r.y + r.height / 2) / innerHeight; });
    assert.ok(y > 0.5 && y < 1, name + ' sits at ' + Math.round(y * 100) + '% of the height');
  };
  await tap(page, 'Moves');
  const filter = button(page, 'Filter moves');
  await low(filter, 'Filter');
  await low(top(page).getByRole('searchbox'), 'Search');
  await layout(page, 'moves');
  await filter.click();
  await see(page, 'What you use');
  await layout(page, 'moves filter');
  assert.ok(await button(page, 'Clear').isDisabled());
  await tap(page, 'Machine');
  await tap(page, 'Back');
  await low(button(page, 'Show 3 moves'), 'Apply');
  await tap(page, 'Show 3 moves');
  assert.equal(await top(page).locator(ui.pane).locator(ui.move).count(), 3);
  await tap(page, 'Filter moves, 2');
  await tap(page, 'Machine');
  await tap(page, 'Cardio');
  await tap(page, 'Show 0 moves');
  await see(page, 'No moves match');
  await tap(page, 'Clear the filter');
  await visible(button(page, /^Squat\b/));
  await tap(page, 'Activity');
  await low(button(page, /^Choose what to show/), 'Period');
  await tap(page, 'Food');
  const day = top(page).locator('.chips .day');
  await low(day, 'Day');
  await low(meal(page), 'Meal box');
  await day.click();
  await see(page, 'Which day?');
  await layout(page, 'days');
  await tap(page, /^Yesterday/);
  await visible(day.filter({ hasText: 'Yesterday' }));
  await visible(food(page, 'Lentil soup, bread'));
  // The same search and filter open from Train.
  await tap(page, 'Train');
  await tap(page, 'Pick another move');
  await low(top(page).getByRole('searchbox'), 'Search while picking');
  await low(button(page, 'Filter moves'), 'Filter while picking');
  await layout(page, 'pick a move');
  await page.goBack();
  // The dock floats: clear of the edges, over the page, and named for readers.
  const dock = await top(page).locator('.dock').boundingBox();
  assert.ok(dock.x >= 12 && dock.y + dock.height <= page.viewportSize().height - 12, 'The dock touches an edge');
  for (const name of ['Train', 'Food', 'Activity', 'Moves', 'You']) await visible(button(page, name));
}

// Nothing about where someone is goes without permission.
async function location(page) {
  const sent = await watchMeals(page);
  const log = async (text, name) => {
    await compose(page, text);
    await visible(food(page, name));
  };
  await tap(page, 'Food');
  await log('i just had 2 eggs n toast lol', '2 eggs and toast');
  assert.ok(!('area' in (await sent())[0]));
  assert.deepEqual(await page.evaluate(() => places), []);
  // The original words stay in the entry.
  await food(page, '2 eggs and toast').click();
  await see(page, /You wrote: i just had 2 eggs n toast lol/);
  await tap(page, 'Close');
  const chip = button(page, 'Use my location');
  await tap(page, 'Use my location');
  await see(page, 'Use your location?');
  await layout(page, 'location');
  await tap(page, 'Not now');
  assert.equal(await chip.getAttribute('aria-pressed'), 'false');
  await tap(page, 'Use my location');
  await see(page, 'Use your location?');
  await tap(page, 'Use my location');
  await visible(chip.and(page.locator('[aria-pressed=true]')));
  await log('Ramen', 'Ramen');
  assert.deepEqual((await sent())[1].area, { lat: 4552, lon: -12268 });
  // Yesterday's dinner was probably eaten somewhere else.
  await tap(page, 'Day before');
  await log('Curry', 'Curry');
  assert.ok(!('area' in (await sent())[2]));
  await tap(page, 'Day after');
  // A long description becomes a short title and stays in the entry.
  const long = 'big chicken burrito bowl with white rice, black beans, extra cheese and guac';
  await log(long, 'Big chicken burrito bowl');
  await food(page, 'Big chicken burrito bowl').click();
  await see(page, new RegExp('You wrote: ' + long));
  await tap(page, 'Close');
  // Access taken away in the phone's settings never blocks a meal.
  await page.clock.setFixedTime(await page.evaluate(() => { window.refuse = true; return Date.now() + 16 * 60000; }));
  await log('Soup', 'Soup');
  assert.ok(!('area' in (await sent())[4]));
  await visible(chip.and(page.locator('[aria-pressed=false]')));
  await tap(page, 'You');
  assert.equal(await top(page).getByRole('switch', { name: 'Rough location with estimates' }).getAttribute('aria-checked'), 'false');
}

const cases = {
  'plan-390': async open => plan(await open()),
  'plan-320': async open => plan(await open('', { width: 320, height: 568, colorScheme: 'dark' })),
  'activity-390': async open => activity(await open('?demo=1')),
  'activity-320': async open => activity(await open('?demo=1', { width: 320, height: 568, colorScheme: 'dark' })),
  location: async open => location(await open('?demo=1')),
  'reach-390': async open => reach(await open('?demo=1')),
  'reach-320': async open => reach(await open('?demo=1', { width: 320, height: 568 })),
  'sign-in': async open => signIn(await open('?demo=empty')),
  'skip-name': async open => skipName(await open('?demo=empty')),
  'rest-days': async open => restDays(await open()),
  backups: async open => backups(await open()),
  upgrade: async open => upgrade(await open()),
  journal: async open => journal(await open('?demo=1', {width: 320, height: 568})),
  estimates: async open => estimates(await open('?demo=1')),
  photos: async open => photos(await open('?demo=1')),
  unfold: async open => unfold(await open('?demo=1', { motion: true })),
  'first-tap': async open => firstTap(await open('?demo=1')),
  moments: async open => { const page = await open('?demo=empty', { motion: true }); await guest(page); await moments(page); },
  calm: async open => calm(await open('?demo=1')),
  slides: async open => slides(await open('?demo=1', { motion: true })),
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
    const rest = await top(page).locator('.rest').first().evaluate(el => [...el.children].map(c => c.getBoundingClientRect()).map(r => [r.top + r.height / 2, r.width]));
    assert.ok(rest.every(([y]) => Math.abs(y - rest[0][0]) < 2) && rest[0][1] > rest[1][1], 'Rest control lost its row');
    await tap(page, 'Moves');
    await layout(page, 'Moves');
    // Every built-in move is drawn. Only someone's own starts with an icon.
    const rows = top(page).locator(ui.pane).locator(ui.move);
    const drawn = rows.filter({ has: page.locator('.f-near') });
    await page.waitForFunction(() => !document.querySelector('.pane:not([hidden]) .thumb svg:empty'));
    assert.ok(await rows.count() >= 27 && await drawn.count() === await rows.count(), 'A move has no picture');
    assert.equal(await rows.locator(ui.tileIcon).count(), 0);
    await tap(page, /^Squat\b/);
    await see(page, 'Adjust the figure');
    await layout(page, 'move detail');
    await tap(page, 'Adjust the figure');
    await visible(button(page, 'Save'));
    await layout(page, 'figure editor');
  };
}
await suite(cases);
