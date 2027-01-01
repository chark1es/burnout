import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { PNG } from 'pngjs';
import { backup, deviceSettings, legacy, migrated } from './legacy.mjs';
import { addFood, begin, button, checkKeyboard, compose, field, food, guest, introduce, layout, see, skipPlan, start, state, suite, tap, top, visible } from './web.mjs';
import { ai, day, meal, send, streak, theme, ui } from './selectors.mjs';
import { gestures, editor } from './touch.mjs';
import { checkGraph, contrast, logLayout, readable } from './layout.mjs';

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
  await tap(page, 'Add again');
  await see(page, 'Add again');
  await layout(page, 'foods to add again');
  await tap(page, 'Add Apple again, 90 kilocalories, Today');
  await totals(368, [8, 30, 4]);
  await tap(page, 'Add again');
  await tap(page, 'Most often');
  await visible(button(page, 'Add Apple again, 90 kilocalories, 2 times'));
  assert.equal(await button(page, /^Add Porridge again/).count(), 0);
  await tap(page, 'Close');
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
        if (reply.body?.estimate) reply.body.estimate.name = window.title;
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
const pixel = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=', 'base64');
async function photos(page) {
  const sent = await watchMeals(page);
  await tap(page, 'Food');
  await tap(page, 'Add a photo');
  await top(page).getByLabel('Choose photo').setInputFiles({
    name: 'meal.png', mimeType: 'image/png',
    buffer: pixel,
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
  await see(page, 'half of it');
  await tap(page, 'Edit and estimate again');
  await see(page, 'The photo wasn’t kept, so say what was in it.');
  await tap(page, 'Close');
  // Without words, what was assumed is never taken for someone's own.
  await page.evaluate(() => {
    window.title = null;
    navigator.clipboard.writeText = async text => { window.copied = text; };
  });
  await tap(page, 'Add a photo');
  await top(page).getByLabel('Choose photo').setInputFiles({ name: 'meal.png', mimeType: 'image/png', buffer: pixel });
  await visible(button(page, 'Remove photo'));
  await send(page).click();
  await see(page, 'Photo of a meal');
  await tap(page, /^Chicken wrap, about 471/);
  await see(page, 'Description');
  assert.equal(await top(page).locator('.parts p').innerText(), 'Estimated with a photo.\nOne large wrap. Grilled, not fried');
  const older = top(page).getByText(/^Saved by an earlier version/);
  assert.equal(await older.count(), 0);
  await tap(page, 'Copy');
  await page.waitForFunction(() => window.copied === 'Chicken wrap');
  await tap(page, 'Edit and estimate again');
  assert.equal(await rewritten(page).inputValue(), 'Chicken wrap');
  await see(page, 'The photo wasn’t kept, so say what was in it.');
  assert.equal(await older.count(), 0);
}

// The original words can be copied, changed and sent again in place.
async function reestimate(page) {
  await page.evaluate(() => {
    navigator.clipboard.writeText = async text => { window.copied = text; };
  });
  const count = () => top(page).locator('.row.food').count();
  const before = await count();
  await compose(page, 'i had a wrap lol');
  await visible(button(page, /^A wrap, about 471/));
  await tap(page, /^A wrap, about 471/);
  await field(page, 'Calories').fill('500');
  await tap(page, 'Save');
  await tap(page, /^A wrap, 500 kilocalories/);
  await tap(page, 'Copy');
  await visible(page.getByText('Copied.'));
  assert.equal(await page.evaluate(() => copied), 'i had a wrap lol');
  await tap(page, 'Edit and estimate again');
  const words = top(page).getByRole('textbox', { name: 'What to estimate' });
  assert.equal(await words.inputValue(), 'i had a wrap lol');
  await rewrite(page, 'Two falafel wraps');
  const cost = await top(page).getByText(/^Uses 1 of the \d+ you have left today/).innerText();
  const left = Number(cost.match(/of the (\d+)/)[1]);
  await layout(page, 'estimate again');
  // Cancel goes back to the words as they were, and nothing is left unsaved.
  await tap(page, 'Cancel');
  await visible(button(page, 'Copy'));
  assert.equal(await words.count(), 0);
  await tap(page, 'Edit and estimate again');
  assert.equal(await words.inputValue(), 'i had a wrap lol');
  await tap(page, 'Cancel');
  await tap(page, 'Close');
  await tap(page, /^A wrap, 500 kilocalories/);
  await tap(page, 'Edit and estimate again');
  await rewrite(page, 'Two falafel wraps');
  // Changed words are not lost by accident.
  await tap(page, 'Close');
  await tap(page, 'Keep editing');
  await tap(page, 'Estimate again');
  await see(page, 'Working it out…');
  assert.equal(await count(), before, 'The old numbers stay next to the new estimate');
  // The same entry, estimated again, and one less for today.
  await tap(page, /^Two falafel wraps, about 471/);
  await see(page, 'Two falafel wraps');
  await tap(page, 'Edit and estimate again');
  await see(page, new RegExp(`^Uses 1 of the ${left - 1} you have left today`));
  await tap(page, 'Close');
  assert.equal(await count(), before + 1);
}

// An empty pad folds when someone taps elsewhere. Written words stay as a draft.
async function drafts(page) {
  await tap(page, 'Food');
  const input = meal(page);
  const focused = () => input.evaluate(el => el === document.activeElement);
  const elsewhere = () => top(page).locator('.macros').click();
  const height = () => input.evaluate(el => el.closest('form').offsetHeight);
  const bar = await height();
  const resting = await top(page).locator('.composer').evaluate(el => el.offsetHeight);
  const draft = button(page, 'Discard draft');
  await input.click();
  assert.ok(await height() > bar + 80);
  await elsewhere();
  assert.equal(await focused(), false);
  assert.equal(await height(), bar);
  assert.equal(await draft.count(), 0);
  // Escape folds it too, and takes the photo buttons with it.
  await input.click();
  await tap(page, 'Add a photo');
  assert.equal(await button(page, 'Add a photo').getAttribute('aria-expanded'), 'true');
  await input.press('Escape');
  assert.equal(await focused(), false);
  assert.equal(await height(), bar);
  assert.equal(await button(page, 'Add a photo').getAttribute('aria-expanded'), 'false');
  // Android can hide the keyboard and leave the field focused.
  await input.click();
  await page.evaluate(() => document.documentElement.style.setProperty('--keyboard', '265px'));
  await visible(page.locator(ui.keyboard));
  await page.evaluate(() => document.documentElement.style.setProperty('--keyboard', '0px'));
  await page.waitForFunction(() => !document.activeElement.matches('textarea'));
  await input.fill('Half a pizza');
  assert.equal(await draft.count(), 0);
  await page.evaluate(() => document.documentElement.style.setProperty('--keyboard', '265px'));
  await visible(page.locator(ui.keyboard));
  await page.evaluate(() => document.documentElement.style.setProperty('--keyboard', '0px'));
  await visible(draft);
  assert.equal(await height(), bar);
  await input.click();
  // Controls beside the pad belong to it.
  await tap(page, 'Add more detail');
  assert.equal(await field(page, 'More detail').count(), 1);
  await field(page, 'More detail').fill('Thin crust');
  await tap(page, 'You');
  await tap(page, 'Food');
  await visible(draft);
  await layout(page, 'draft');
  assert.equal(await focused(), false);
  // More detail folds away with the pad, and its first words stay as a cue.
  const composer = () => top(page).locator('.composer').evaluate(el => el.offsetHeight);
  const cue = top(page).locator('.also');
  const put = async () => {
    await visible(cue);
    assert.equal(await field(page, 'More detail').isVisible(), false);
    assert.equal(await height(), bar);
    assert.equal(await composer(), resting, 'A draft takes more room than an empty bar');
    const [camera, hint] = [await button(page, 'Add a photo').boundingBox(), await cue.boundingBox()];
    assert.ok(hint.x >= camera.x + camera.width, 'The detail lies on the camera');
  };
  await put();
  assert.match(await cue.innerText(), /Thin crust$/);
  // Coming back to the pad brings both back.
  await input.click();
  await visible(field(page, 'More detail'));
  assert.equal(await field(page, 'More detail').inputValue(), 'Thin crust');
  await elsewhere();
  await put();
  await page.reload();
  await tap(page, 'Food');
  await visible(draft);
  assert.equal(await input.inputValue(), 'Half a pizza');
  assert.equal(await field(page, 'More detail').inputValue(), 'Thin crust');
  await put();
  await draft.click();
  assert.equal(await input.inputValue(), '');
  await page.getByRole('status').getByRole('button', { name: 'Undo' }).click();
  assert.equal(await input.inputValue(), 'Half a pizza');
  assert.equal(await field(page, 'More detail').inputValue(), 'Thin crust');
  assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem('burnout.preview.1.draft'))), ['Half a pizza', 'Thin crust']);
  // However much was written, a draft folds to one line.
  await input.fill(Array(9).fill('Chicken with rice and beans').join('\n'));
  await input.press('Escape');
  await visible(draft);
  assert.equal(await height(), bar);
  // Its second line does not show through the detail either.
  const look = async words => {
    await input.fill(words);
    await input.press('Escape');
    await put();
    await page.waitForTimeout(100);
    return PNG.sync.read(await top(page).locator('.composer form').screenshot()).data;
  };
  assert.ok((await look('Half a pizza')).equals(await look('Half a pizza\nCola')), 'A second line runs into the detail');
  await input.fill('Half a pizza');
  await send(page).click();
  await visible(button(page, /^Half a pizza, about 471/));
  assert.equal(await draft.count(), 0);
  assert.equal(await page.evaluate(() => localStorage.getItem('burnout.preview.1.draft')), null);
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
  await see(page, 'Grilled wrap\nFresh tortilla');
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
  await reestimate(page);
  // Too long for a name: say so and keep every word.
  await meal(page).fill('a'.repeat(236));
  await ai(page, true).click();
  await visible(ai(page, false));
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

// What is left glides out of the star and back, and the star pours and drains.
async function star(page) {
  await tap(page, 'Food');
  await page.waitForTimeout(700);
  const watch = (act, measure) => page.evaluate(async ([act, measure]) => {
    const read = { width: () => document.querySelector('.ai').offsetWidth, level: () => new DOMMatrix(getComputedStyle(document.querySelector('.liquid')).transform).m42,
      card: () => document.querySelector('.wrote').offsetHeight }[measure];
    const seen = [read()], bar = document.querySelector('.composer').offsetHeight;
    document.querySelector(act).click();
    for (const end = performance.now() + 1300; performance.now() < end;) {
      await new Promise(requestAnimationFrame);
      seen.push(read());
      if (document.querySelector('.composer').offsetHeight !== bar) throw Error('The composer changed its height');
    }
    return seen;
  }, [act, measure]);
  const glides = (seen, way, name) => {
    const [a, b] = [seen[0], seen.at(-1)];
    assert.ok(Math.sign(b - a) === way, name + ' went from ' + a + ' to ' + b);
    assert.ok(new Set(seen.filter(v => Math.min(a, b) + 1 < v && v < Math.max(a, b) - 1)).size > 3, name + ' snapped: ' + seen);
  };
  glides(await watch('.star', 'width'), 1, 'Opening');
  await see(page, '17 of 20 left today');
  glides(await watch('.star', 'width'), -1, 'Closing');
  await visible(button(page, 'Daily estimates'));
  assert.ok(!await top(page).getByText('17 of 20 left today').isVisible());
  glides(await watch('.ai [role=switch]', 'level'), 1, 'Draining');
  glides(await watch('.ai [role=switch]', 'level'), -1, 'Pouring');
  await page.waitForTimeout(2600);
  assert.equal(await page.locator('.star [data-play]').count(), 0, 'It never comes to rest');
  // The card in the sheet opens up for editing and closes again.
  await compose(page, 'Grilled wrap');
  await food(page, 'Grilled wrap').click();
  await see(page, 'What you wrote');
  await page.waitForTimeout(500);
  glides(await watch('.wrote .acts button:last-child', 'card'), 1, 'Editing');
  glides(await watch('.redo .btn.soft', 'card'), -1, 'Cancelling');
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
  await see(page, 'What you wrote');
  await see(page, 'i just had 2 eggs n toast lol');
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
  await see(page, 'What you wrote');
  await see(page, long);
  await tap(page, 'Close');
  // Access taken away in the phone's settings never blocks a meal.
  await page.clock.setFixedTime(await page.evaluate(() => { window.refuse = true; return Date.now() + 16 * 60000; }));
  await log('Soup', 'Soup');
  assert.ok(!('area' in (await sent())[4]));
  await visible(chip.and(page.locator('[aria-pressed=false]')));
  await tap(page, 'You');
  assert.equal(await top(page).getByRole('switch', { name: 'Rough location with estimates' }).getAttribute('aria-checked'), 'false');
}

// What the service says is left, from the next time it is asked.
async function quota(page, estimates) {
  await page.evaluate(next => {
    if (!window.quota) {
      const browser = BurnoutPlatform.browser.bind(BurnoutPlatform);
      BurnoutPlatform.browser = (command, args) => browser(command, args).then(text => {
        const reply = command === 'account_request' && JSON.parse(text);
        if (!reply?.body?.estimates) return text;
        Object.assign(reply.body.estimates, window.quota);
        return JSON.stringify(reply);
      });
    }
    window.quota = next;
  }, estimates);
}

// However much it says, the star and its switch stay whole beside the fade.
async function quotaFits(page, scales) {
  await tap(page, 'Food');
  const star = top(page).locator('.star');
  const hours = '2026-12-30T00:00:00Z', minutes = '2026-12-29T18:45:00Z';
  const states = [
    [{ used: 20, limit: 20, resets_at: hours }, '0 of 20 left today, resets in 6 hours', '0 left · resets in 6h'],
    [{ used: 20, limit: 20, resets_at: minutes }, '0 of 20 left today, resets in 45 minutes', '0 left · resets in 45m'],
    [{ used: 3, limit: 20, resets_at: hours }, '17 of 20 left today', '17 of 20 left'],
    [{ used: 1, limit: 1000, resets_at: hours }, '999 of 1,000 left today', '999 of 1,000 left'],
    [{ used: 1, limit: 10000, resets_at: hours }, '9,999 of 10,000 left today', '9,999 of 10,000 left'],
  ];
  for (const scale of scales) {
    await page.evaluate(scale => { document.documentElement.style.fontSize = scale + '%'; }, scale);
    for (const [estimates, spoken, shown] of states) {
      const name = shown + ' at ' + scale + '%';
      await quota(page, estimates);
      // Scrolled along the row, it comes back whole.
      await top(page).locator('.chips').evaluate(el => { el.scrollLeft = 12; });
      await star.click();
      await visible(button(page, spoken));
      const found = await page.evaluate(() => {
        const chips = document.querySelector('.chips'), ai = chips.querySelector('.ai'), words = ai.querySelector('.words');
        const fade = Number(getComputedStyle(chips).maskImage.match(/100% - (\d+)px/)[1]);
        const inside = (a, b) => a.left >= b.left - 0.5 && a.right <= b.right + 0.5 && a.top >= b.top - 0.5 && a.bottom <= b.bottom + 0.5;
        const box = el => el.getBoundingClientRect(), toggle = ai.querySelector('[role=switch]'), at = box(toggle);
        return {
          left: box(ai).left, right: box(ai).right, edge: box(chips).right - fade,
          whole: [...ai.querySelectorAll('svg,.words,[role=switch],.toggle')].every(el => inside(box(el), box(ai))) && inside(box(words), box(ai.querySelector('.star')))
            && words.scrollWidth <= words.clientWidth && inside(box(ai), { ...box(chips).toJSON() }),
          apart: box(words).right <= at.left,
          reached: [0.05, 0.5, 0.95].every(x => toggle.contains(document.elementFromPoint(at.left + at.width * x, at.top + at.height / 2))),
          text: words.innerText.replace(/\s+/g, ' ').trim(),
        };
      });
      assert.ok(found.left >= 0 && found.right <= found.edge, name + ' reaches the fade: ' + JSON.stringify(found));
      assert.ok(found.whole && found.apart && found.reached, name + ' is cut off: ' + JSON.stringify(found));
      assert.ok(found.text.startsWith(shown), found.text);
      await layout(page, name);
      await star.click();
    }
  }
}

// The last estimate shows, and every one after it a little more.
async function lastEstimate(page) {
  await tap(page, 'Food');
  const star = top(page).locator('.star');
  const look = async left => {
    await quota(page, { used: 20 - left });
    await star.click();
    await visible(button(page, new RegExp('^' + left + ' of 20 left today')));
    const box = await star.locator('svg').boundingBox();
    const image = PNG.sync.read(await page.screenshot({ clip: box }));
    await star.click();
    return image;
  };
  const shots = {};
  for (const left of [0, 1, 3, 10, 17, 20]) shots[left] = await look(left);
  const changed = (a, b) => {
    let n = 0;
    for (let i = 0; i < a.data.length; i += 4) n += Math.hypot(...[0, 1, 2].map(c => a.data[i + c] - b.data[i + c])) > 60;
    return n;
  };
  const filled = [1, 3, 10, 17, 20].map(left => changed(shots[left], shots[0]));
  assert.ok(filled[0] >= 60, 'One left looks like none: ' + filled + ' pixels');
  // Clearly less than three, and always growing.
  assert.ok(filled[1] > filled[0] * 1.3, 'One looks like three: ' + filled);
  assert.ok(filled.every((n, i) => !i || n > filled[i - 1]), 'Not in order: ' + filled);
  // Off is as empty as none.
  await ai(page, true).click();
  await visible(ai(page, false));
  const level = () => page.locator('.liquid').evaluate(el => new DOMMatrix(getComputedStyle(el).transform).m42);
  assert.equal(await level(), 25);
}

// Without an answer from the service nobody knows the limit. That is not a no.
async function unknownQuota(open) {
  const page = await open('?demo=1');
  await page.addInitScript(() => {
    window.offline = true;
    let platform;
    Object.defineProperty(window, 'BurnoutPlatform', { configurable: true, get: () => platform, set(value) {
      platform = value;
      const browser = value.browser.bind(value);
      value.browser = (command, args) => command === 'account_request' && window.offline
        ? new Promise((_, no) => setTimeout(no, 400, Error('offline'))) : browser(command, args);
    } });
  });
  await page.reload();
  await tap(page, 'Food');
  await page.waitForTimeout(600);
  await tap(page, 'Daily estimates');
  await visible(button(page, 'Checking limit…'));
  assert.equal(await top(page).getByText('Estimates are a paid extra').count(), 0);
  await visible(button(page, 'Limit unknown. Burnout can’t be reached.'));
  await layout(page, 'unknown limit');
  await top(page).locator('.star').click();
  await page.evaluate(() => { window.offline = false; });
  await tap(page, 'Daily estimates');
  await visible(button(page, '17 of 20 left today'));
  // Someone without access still gets the explanation.
  const other = await open('?demo=empty');
  await guest(other);
  await tap(other, 'Food');
  await tap(other, 'Daily estimates');
  await visible(top(other).getByRole('heading', { name: 'Estimates' }));
}

const rewritten = page => top(page).getByRole('textbox', { name: 'What to estimate' });
// The caret arrives a frame after the box opens. Typing waits for it, as people do.
async function rewrite(page, words) {
  await page.waitForFunction(() => document.activeElement.ariaLabel === 'What to estimate');
  await rewritten(page).fill(words);
}
const names = page => top(page).locator('.foods').evaluate(el => [...el.children].filter(e => e.matches('.food,.pending'))
  .map(e => (e.querySelector('.name') || e.querySelector(':scope > span:not(.shot)')).innerText));

// Changing the words and changing the numbers never cost each other.
async function rewriting(page) {
  const sent = await watchMeals(page);
  await tap(page, 'Food');
  const open = async () => { await tap(page, /^Porridge with banana, /); await tap(page, 'Edit and estimate again'); await visible(rewritten(page)); };
  await open();
  // Saving would drop the words, so it is out of reach until they are settled.
  for (const name of ['Save', 'Delete']) assert.equal(await button(page, name).count(), 0, name + ' competes');
  await rewrite(page, 'Porridge, two bowls');
  await field(page, 'Food').press('Enter');
  await visible(rewritten(page));
  await layout(page, 'rewriting');
  await tap(page, 'Cancel');
  await visible(button(page, 'Save'));
  // Cancel takes back the words alone.
  await field(page, 'Food').fill('My porridge');
  await field(page, 'Calories').fill('401');
  await tap(page, 'Edit and estimate again');
  assert.equal(await rewritten(page).inputValue(), 'Porridge with banana');
  await rewrite(page, 'Something else');
  await tap(page, 'Cancel');
  const kept = async () => assert.deepEqual([await field(page, 'Food').inputValue(), await field(page, 'Calories').inputValue()], ['My porridge', '401']);
  await kept();
  // Changed by hand, a new estimate asks first and costs nothing until then.
  await tap(page, 'Edit and estimate again');
  await rewrite(page, 'Porridge, two bowls');
  await tap(page, 'Estimate again');
  await see(page, 'You also changed the name or numbers by hand. A new estimate replaces those changes.');
  await layout(page, 'replace question');
  const back = button(page, 'Go back');
  await page.waitForFunction(() => document.activeElement?.innerText === 'Go back');
  assert.equal(await button(page, 'Estimate again').count(), 0);
  await back.click();
  await page.waitForFunction(() => document.activeElement.innerText === 'Estimate again');
  assert.equal(await rewritten(page).inputValue(), 'Porridge, two bowls');
  await kept();
  assert.deepEqual(await sent(), []);
  // Kept and saved, without an estimate.
  await tap(page, 'Cancel');
  await tap(page, 'Save');
  await visible(button(page, /^My porridge, 401 kilocalories/));
  // Replaced on purpose.
  await tap(page, /^My porridge, 401/);
  await field(page, 'Calories').fill('402');
  await tap(page, 'Edit and estimate again');
  await rewrite(page, 'Porridge, two bowls');
  await tap(page, 'Estimate again');
  await tap(page, 'Replace and estimate');
  await visible(button(page, /^Porridge, two bowls, about 471/));
  // With nothing changed by hand it takes one tap.
  await tap(page, /^Porridge, two bowls, about 471/);
  await tap(page, 'Edit and estimate again');
  await tap(page, 'Estimate again');
  await see(page, 'Working it out…');
  await visible(button(page, /^Porridge, two bowls, about 471/));
  assert.deepEqual((await sent()).map(m => m.text), ['Porridge, two bowls', 'Porridge, two bowls']);
}

// Every word comes back as it was typed, however much there was.
async function wording(page) {
  const sent = await watchMeals(page);
  await tap(page, 'Food');
  const pad = meal(page), start = 'Breakfast:\n\n  2 eggs\n\n\n  toast\n\nLunch: ';
  const words = start + 'x'.repeat(400 - start.length), more = 'y'.repeat(300);
  await pad.click();
  await page.keyboard.insertText(words + 'lost');
  assert.equal(await pad.inputValue(), words);
  await tap(page, 'Add more detail');
  await field(page, 'More detail').click();
  await page.keyboard.insertText(more + 'lost');
  assert.equal(await field(page, 'More detail').inputValue(), more);
  await page.evaluate(() => { window.title = 'Long meal'; });
  await send(page).click();
  await tap(page, /^Long meal, about 471/);
  const shown = top(page).locator('.wrote p').first();
  assert.equal(await shown.textContent(), words + '\n' + more);
  assert.ok((await shown.innerText()).startsWith('Breakfast:\n\n  2 eggs\n\n\n  toast\n\nLunch:'), 'Lines or indents are gone');
  await see(page, 'One large wrap. Grilled, not fried');
  // The same room when estimating again, so nothing is cut there either.
  await tap(page, 'Edit and estimate again');
  assert.equal(await rewritten(page).inputValue(), words + '\n' + more);
  assert.equal(await rewritten(page).getAttribute('maxlength'), '701');
  await tap(page, 'Estimate again');
  await see(page, 'Working it out…');
  await tap(page, /^Long meal, about 471/);
  assert.equal(await shown.textContent(), words + '\n' + more);
  assert.equal((await sent())[1].text, words + '\n' + more);
  await tap(page, 'Close');
  // An answer stays with the question it belongs to.
  await page.evaluate(() => { window.title = null; });
  await compose(page, 'stuff');
  const answer = top(page).getByPlaceholder('Your answer');
  assert.equal(await answer.getAttribute('maxlength'), '300');
  await answer.fill('One large wrap');
  await tap(page, 'Send');
  await tap(page, /^Stuff, about 471/);
  assert.equal(await shown.textContent(), 'stuff\nOne large wrap');
}

// Nothing that folds keeps the keyboard, not even while it closes.
async function folding(page) {
  await tap(page, 'Food');
  await tap(page, /^Porridge with banana, /);
  const edit = button(page, 'Edit and estimate again');
  await visible(edit);
  await page.waitForTimeout(600);
  const tabbing = async (name, keys) => {
    const seen = new Set();
    for (const key of keys) {
      await page.keyboard.press(key);
      const at = await page.evaluate(() => {
        const el = document.activeElement;
        return { folded: !!el.closest('.reveal:not(.open)'), inside: !!el.closest('.sheet,.layer:not(.covered)'), el: el.ariaLabel || el.innerText?.slice(0, 30) || el.tagName };
      });
      assert.ok(!at.folded, name + ': ' + key + ' reached ' + at.el + ' in something folded');
      assert.ok(at.inside, name + ': ' + key + ' left the sheet for ' + at.el);
      seen.add(at.el);
    }
    assert.ok(seen.size > 2, name + ' did not move: ' + [...seen]);
  };
  // Moving the focus never pushes what unfolded out of its own box.
  const settled = async name => assert.deepEqual(await page.evaluate(() => [...document.querySelectorAll('.reveal.open > div')]
    .filter(el => el.checkVisibility() && (el.scrollTop || el.scrollHeight > el.clientHeight + 1))
    .map(el => [el.innerText.slice(0, 40), el.scrollTop, el.scrollHeight, el.clientHeight])), [], name + ' is cut off');
  const keys = [...Array(7).fill('Tab'), ...Array(14).fill('Shift+Tab')];
  for (let round = 0; round < 2; round++) {
    // At once, and again when everything has settled.
    await edit.click();
    assert.equal(await page.locator('.reveal:not(.open):not([inert])').count(), 0, 'Folded but within reach');
    await page.waitForFunction(() => document.activeElement.ariaLabel === 'What to estimate');
    await tabbing('Opening', keys);
    await page.waitForTimeout(500);
    await tabbing('Open', keys);
    await settled('Open');
    const sheet = await top(page).locator('.sheet').boundingBox();
    assert.ok(sheet.y >= 59, 'The sheet went under the clock: ' + sheet.y);
    await layout(page, 'rewriting with the caret in it');
    await rewritten(page).focus();
    await button(page, 'Cancel').click();
    await page.waitForFunction(() => document.activeElement.innerText === 'Edit and estimate again');
    await tabbing('Closing', keys);
    await page.waitForTimeout(500);
    await tabbing('Closed', keys);
    await settled('Closed');
  }
  // What takes the place of a link takes its focus, without opening a keyboard.
  await page.keyboard.press('Tab');
  await button(page, 'Fibre, sugar, salt…').focus();
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => document.activeElement.ariaLabel === 'Fibre, sugar, salt');
  await page.keyboard.press('Tab');
  assert.ok(await field(page, 'Fibre').evaluate(el => el === document.activeElement));
}

// Saves these foods, as [name, kcal, hour of 29 December], and opens the diary.
async function seed(page, foods) {
  await begin(page);
  await page.evaluate(foods => {
    const saved = JSON.parse(localStorage.burnout);
    saved.foods = foods.map(([name, kcal, hour], i) => ({
      id: 'seed-' + i, day: '2026-12-29', tz_offset_min: 0, at_ms: Date.UTC(2026, 11, 29, 0, 0, i) + hour * 36e5, name, detail: '',
      nutrition: { kcal, protein_mg: 0, carbs_mg: 0, fat_mg: 0, fiber_mg: null, sugar_mg: null, sat_fat_mg: null, sodium_mg: null },
      source: 'manual', edited: false, items: [],
    }));
    localStorage.burnout = JSON.stringify(saved);
  }, foods);
  await page.reload();
  await tap(page, 'Food');
  await page.waitForTimeout(700);
}

// The switch stays under the finger, whatever either list holds.
async function addAgain(page) {
  const long = 'Unbroken'.repeat(25);
  const many = Array.from({ length: 24 }, (_, i) => ['Food ' + i, 100 + i, i % 12]);
  const still = async name => {
    await tap(page, 'Add again');
    await page.waitForTimeout(600);
    // Back and forth, mostly before the lists have arrived.
    const seen = await page.evaluate(async () => {
      const tops = () => ['.sheet-head', '.seg', '.sheet'].map(s => document.querySelector(s).getBoundingClientRect().top);
      const [recent, often] = document.querySelectorAll('.lists > .sheet-body');
      const x = () => recent.getBoundingClientRect().left / recent.offsetWidth;
      const buttons = document.querySelectorAll('.seg button'), places = [tops()], turns = [];
      const frame = () => new Promise(requestAnimationFrame);
      for (const [i, frames] of [30, 5, 5, 4, 6, 5, 40, 40].entries()) {
        const before = x();
        buttons[(i + 1) % 2].click();
        await frame(); await frame();
        turns.push(Math.abs(x() - before));
        for (let n = 0; n < frames; n++) { await frame(); places.push(tops()); }
        if (recent.inert === often.inert) throw Error('Both lists are within reach');
      }
      return { places, turns, end: [recent.inert, often.inert], x: x() };
    });
    for (const at of seen.places) for (const [i, y] of at.entries()) assert.ok(Math.abs(y - seen.places[0][i]) < 0.5, name + ' moved: ' + JSON.stringify([seen.places[0], at]));
    assert.ok(Math.max(...seen.turns) < 0.6, name + ' snapped over: ' + seen.turns);
    assert.deepEqual(seen.end, [false, true]);
    assert.ok(Math.abs(seen.x) < 0.01, name + ' never arrived');
  };
  await seed(page, [...many, ['Apple', 90, 13], ['Apple', 90, 14], [long, 1234, 15]]);
  await still('One favourite');
  await visible(button(page, 'Add Apple again, 90 kilocalories, Today'));
  // A name without a space makes room for its calories.
  const row = button(page, 'Add ' + long + ' again, 1234 kilocalories, Today');
  assert.ok(await row.evaluate(el => {
    const [name, kcal] = [el.children[0], el.querySelector('.end')];
    const range = document.createRange();
    range.selectNodeContents(name);
    return range.getBoundingClientRect().right <= kcal.getBoundingClientRect().left && el.scrollWidth <= el.clientWidth;
  }), 'A long name runs into the calories');
  await layout(page, 'a long name to add again');
  await tap(page, 'Most often');
  await visible(button(page, 'Add Apple again, 90 kilocalories, 2 times'));
  assert.equal(await button(page, /^Add .* again/).count(), 1);
  // The last choice is there straight away next time.
  await page.waitForTimeout(500);
  await tap(page, 'Close');
  await tap(page, 'Add again');
  await visible(button(page, 'Add Apple again, 90 kilocalories, 2 times'));
  await tap(page, 'Recent');
  await tap(page, 'Close');
  await page.evaluate(() => {
    const saved = JSON.parse(localStorage.burnout);
    saved.foods = saved.foods.filter(f => f.id !== 'seed-24');
    localStorage.burnout = JSON.stringify(saved);
  });
  await page.reload();
  await tap(page, 'Food');
  await page.waitForTimeout(700);
  await still('No favourites');
  await tap(page, 'Most often');
  await see(page, 'No favourites yet');
}

// An older meal estimated again stays where it is in the day.
async function inPlace(page) {
  await tap(page, 'Food');
  const order = ['Porridge with banana', 'Flat white', 'Chicken wrap and a side salad', 'Greek yoghurt, honey'];
  assert.deepEqual(await names(page), order);
  // The diary also shows behind the sheet.
  const scroll = () => page.locator(ui.pane).evaluate(el => el.scrollTop);
  const again = async (row, words) => {
    await tap(page, row);
    await tap(page, 'Edit and estimate again');
    await rewrite(page, words);
    const before = await scroll();
    await tap(page, 'Estimate again');
    await top(page).locator('.pending').waitFor();
    assert.equal(await scroll(), before, 'The page moved as ' + words + ' started waiting');
  };
  const first = (name, when) => names(page).then(now => assert.deepEqual(now, [name, ...order.slice(1)], when));
  // Long enough for someone to have looked at the page before the reply.
  await again(/^Porridge with banana, /, 'Oats');
  await first('Oats', 'waiting');
  const before = await scroll();
  await visible(button(page, /^Oats, about 471/));
  await first('Oats', 'done');
  assert.equal(await scroll(), before, 'The page moved');
  await again(/^Oats, about/, 'fail');
  await see(page, 'Estimates aren’t available right now.');
  await first('fail', 'failed');
  await layout(page, 'failed in place');
  await tap(page, 'Try again');
  await see(page, 'Working it out…');
  await first('fail', 'trying again');
  await see(page, 'Estimates aren’t available right now.');
  // Whoever gives up has the old numbers back.
  await tap(page, 'Remove');
  await visible(button(page, /^Oats, about 471/));
  await first('Oats', 'given up');
  await again(/^Oats, about/, 'stuff');
  await see(page, 'What was in it, and roughly how much?');
  await first('stuff', 'asked');
  await top(page).getByPlaceholder('Your answer').fill('One wrap');
  await tap(page, 'Send');
  await visible(button(page, /^Stuff, about 471/));
  await first('Stuff', 'answered');
  await again(/^Stuff, about/, 'slow roast');
  await page.clock.setFixedTime(await page.evaluate(() => Date.now() + 21000));
  await tap(page, 'Stop');
  await see(page, 'Stopped.');
  await first('slow roast', 'stopped');
  // A new meal still goes to the end.
  await compose(page, 'Tea');
  await visible(food(page, 'Tea'));
  assert.deepEqual(await names(page), ['slow roast', ...order.slice(1), 'Tea']);
}

// What played once is over, whenever someone leaves and comes back.
async function visits(page) {
  const playing = () => page.evaluate(() => document.getAnimations()
    .filter(a => a.animationName && a.effect.getTiming().iterations !== Infinity && a.effect.target.closest('.pane:not([hidden]) .foods, .pane:not([hidden]) .composer'))
    .map(a => a.animationName));
  const visit = async () => {
    await button(page, 'Train').click();
    await page.waitForTimeout(250);
    await button(page, 'Food').click();
    const seen = new Set();
    for (let i = 0; i < 8; i++) { await page.waitForTimeout(40); for (const name of await playing()) seen.add(name); }
    return [...seen].sort();
  };
  await tap(page, 'Food');
  // Leaving halfway through the first pour and the first rows.
  await page.waitForTimeout(200);
  assert.deepEqual(await visit(), [], 'after a first look');
  await tap(page, 'Daily estimates');
  await page.waitForTimeout(150);
  assert.ok((await playing()).some(n => n.startsWith('twinkle')), 'The star did not answer');
  assert.deepEqual(await visit(), [], 'halfway through a tap on the star');
  // Halfway through an arrival, with the star pouring and the squares burning out.
  await compose(page, 'Toast');
  await page.waitForFunction(() => document.querySelector('.food.fresh .embers') && document.querySelector('.liquid[data-play]'));
  const arrival = await playing();
  for (const name of ['burn-out', 'count-in', 'wash']) assert.ok(arrival.includes(name), name + ' did not play: ' + arrival);
  assert.deepEqual(await visit(), [], 'halfway through an arrival');
  assert.equal(await page.locator('.embers,.food.fresh').count(), 0, 'Burnt out but still there');
  // Left alone to finish.
  await compose(page, 'Soup');
  await visible(food(page, 'Soup'));
  await page.waitForTimeout(4200);
  assert.equal(await page.locator('.embers,.food.fresh,.food.arriving,.star [data-play]').count(), 0);
  assert.deepEqual(await visit(), [], 'after an arrival');
  await compose(page, 'fail');
  await see(page, 'Estimates aren’t available right now.');
  await page.waitForTimeout(700);
  assert.deepEqual(await visit(), [], 'with a problem waiting');
  await tap(page, 'Remove');
  // What happened elsewhere waits to be seen, and is then seen once.
  await compose(page, 'Curry');
  await button(page, 'Train').click();
  await page.waitForTimeout(2400);
  await button(page, 'Food').click();
  await page.waitForTimeout(120);
  const late = await playing();
  for (const name of ['count-in', 'slosh']) assert.ok(late.some(n => n.startsWith(name)), name + ' was missed: ' + late);
  assert.deepEqual(await visit(), [], 'after seeing it');
}

// A demo never touches the words of someone using the app in this browser.
async function draftStorage(page) {
  const stored = key => page.evaluate(key => localStorage.getItem(key), key);
  await begin(page);
  await tap(page, 'Food');
  await meal(page).fill('Real words');
  await top(page).locator('.macros').click();
  assert.deepEqual(JSON.parse(await stored('burnout.draft')), ['Real words', '']);
  const origin = new URL(page.url()).origin;
  await page.goto(origin + '/?demo=1');
  await tap(page, 'Food');
  assert.equal(await meal(page).inputValue(), '');
  await meal(page).fill('Demo words');
  await top(page).locator('.macros').click();
  assert.deepEqual(JSON.parse(await stored('burnout.preview.1.draft')), ['Demo words', '']);
  await tap(page, 'Discard draft');
  assert.equal(await stored('burnout.preview.1.draft'), null);
  assert.deepEqual(JSON.parse(await stored('burnout.draft')), ['Real words', '']);
  await page.goto(origin + '/');
  await tap(page, 'Food');
  assert.equal(await meal(page).inputValue(), 'Real words');
  // No room: said once, and the words stay on the pad.
  await page.evaluate(() => {
    const keep = Storage.prototype.setItem;
    Storage.prototype.setItem = function (key, value) {
      if (key.endsWith('.draft')) throw new DOMException('Full', 'QuotaExceededError');
      return keep.call(this, key, value);
    };
  });
  await meal(page).fill('Real words, and more');
  const notice = page.getByRole('alert').filter({ hasText: 'Couldn’t keep this draft on your device.' });
  await visible(notice);
  await notice.getByRole('button', { name: 'Dismiss' }).click();
  await notice.waitFor({ state: 'detached' });
  await meal(page).fill('Real words, and more still');
  await page.waitForTimeout(100);
  assert.equal(await notice.count(), 0, 'Said at every letter');
  assert.equal(await meal(page).inputValue(), 'Real words, and more still');
}

// Without the clipboard API the words go through a text box that leaves no trace.
async function clipboard(page) {
  await tap(page, 'Food');
  await tap(page, /^Porridge with banana, /);
  await page.evaluate(() => {
    navigator.clipboard.writeText = async () => { throw Error('refused'); };
    document.execCommand = () => { window.copied = document.activeElement.value; if (window.broken) throw Error('broken'); return true; };
  });
  const copy = async text => {
    const boxes = await page.locator('textarea').count();
    await button(page, 'Copy').focus();
    await page.keyboard.press('Enter');
    await visible(page.getByText(text));
    assert.equal(await page.evaluate(() => copied), 'Porridge with banana');
    assert.equal(await page.locator('textarea').count(), boxes, 'The text box stayed');
    assert.match(await page.evaluate(() => document.activeElement.ariaLabel), /^Cop(y|ied)$/);
  };
  await copy('Copied.');
  await visible(button(page, 'Copy'));
  await page.evaluate(() => { window.broken = true; });
  await copy('Couldn’t copy that. Select the text and copy it.');
}

// Orange words on a tinted card need more ink than on the page, also in a
// browser that cannot mix colours.
async function actions(page, mixing) {
  if (!mixing) {
    const dropped = await page.evaluate(() => {
      let dropped = 0;
      for (const sheet of document.styleSheets) for (let i = sheet.cssRules.length; i--;) {
        const rule = sheet.cssRules[i];
        if (rule instanceof CSSSupportsRule && rule.conditionText.includes('color-mix')) { sheet.deleteRule(i); dropped++; }
      }
      return dropped;
    });
    assert.ok(dropped > 5, 'Nothing to fall back from');
  }
  for (const mode of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme: mode });
    await visible(theme(page, mode));
    if (mode === 'light') await tap(page, 'Food');
    await tap(page, /^Porridge with banana, /);
    for (const name of ['Copy', 'Edit and estimate again']) await readable(button(page, name), name + ' in ' + mode, 4.8);
    await tap(page, 'Edit and estimate again');
    await readable(button(page, 'Estimate again'), 'Estimate again in ' + mode);
    // The caret would otherwise take the digit along to the words.
    await page.waitForFunction(() => document.activeElement.ariaLabel === 'What to estimate');
    await field(page, 'Calories').fill('1');
    await tap(page, 'Estimate again');
    for (const name of ['Go back', 'Replace and estimate']) await readable(button(page, name), name + ' in ' + mode);
    await tap(page, 'Close');
    await tap(page, 'Discard changes');
  }
}

// Holds every estimate back until release(), as a slow connection would, or
// another command, like a phone still looking for its location.
async function hold(page, what = '/nutrition/estimate') {
  await page.evaluate(what => {
    const browser = BurnoutPlatform.browser.bind(BurnoutPlatform), gate = new Promise(open => { window.release = open; });
    BurnoutPlatform.browser = async (command, args) => {
      if ((command + ' ' + args).includes(what)) await gate;
      return browser(command, args);
    };
  }, what);
  return () => page.evaluate(() => window.release());
}

// Another device changes a food, or deletes it without a change, and a sync
// brings that here. The sheet on top stays as it is.
async function elsewhere(page, name, change) {
  const id = (await page.evaluate(() => JSON.parse(localStorage['burnout.preview.1']).foods)).find(f => f.name === name && f.day === '2026-12-29').id;
  // In step with the account first, or this would be a conflict of two edits.
  await page.waitForFunction(id => {
    const sent = window.agreed?.[id], food = JSON.parse(localStorage['burnout.preview.1']).foods.find(f => f.id === id);
    return JSON.parse(localStorage['burnout.preview.1.sync'] || '{}').known?.['food/' + id] && (!sent || (sent.name === food.name && sent.detail === food.detail));
  }, id);
  await page.evaluate(([id, change]) => {
    if (!window.incoming) {
      const browser = BurnoutPlatform.browser.bind(BurnoutPlatform);
      window.incoming = []; window.agreed = {}; window.remote = 1000;
      BurnoutPlatform.browser = async (command, args) => {
        const reply = await browser(command, args);
        if (command !== 'account_request' || !args.includes('/v1/sync')) return reply;
        // What this phone sends from here on comes after what it received.
        const page = JSON.parse(reply);
        if (page.body.results) {
          for (const result of page.body.results) result.rev = ++window.remote;
          for (const { id, data } of JSON.parse(args).body.changes) window.agreed[id] = data;
        } else page.body.records = window.incoming.splice(0);
        page.body.cursor = window.remote;
        return JSON.stringify(page);
      };
    }
    const food = JSON.parse(localStorage['burnout.preview.1']).foods.find(f => f.id === id);
    const data = change && { ...food, ...change, nutrition: { ...food.nutrition, ...change.nutrition } };
    window.agreed[id] = data;
    window.incoming.push({ kind: 'food', id, rev: ++window.remote, deleted: !data, data });
    window.dispatchEvent(new Event('online'));
  }, [id, change]);
  await page.waitForFunction(([id, change]) => {
    const food = JSON.parse(localStorage['burnout.preview.1']).foods.find(f => f.id === id);
    return change ? food && Object.entries(change).every(([k, v]) => k === 'nutrition' ? food.nutrition.kcal === v.kcal : food[k] === v) : !food;
  }, [id, change]);
}

// Numbers that arrived from another device are never replaced unseen.
async function conflicts(page) {
  const sent = await watchMeals(page);
  await page.evaluate(() => { navigator.clipboard.writeText = async text => { window.copied = text; }; });
  await tap(page, 'Food');
  const changed = 'This meal was changed on another device, so nothing was sent. Copy your words, then close this and open the meal again.';
  const edit = async (row, words) => {
    await tap(page, row);
    await tap(page, 'Edit and estimate again');
    await rewrite(page, words);
  };
  // Nothing is sent, and the words stay within reach.
  const refused = async (message, words) => {
    await see(page, message);
    await page.waitForFunction(() => document.activeElement.innerText === 'Copy your words');
    assert.equal(await rewritten(page).inputValue(), words);
    for (const name of ['Estimate again', 'Replace and estimate', 'Save']) assert.equal(await button(page, name).count(), 0, name + ' is still offered');
    await layout(page, 'changed elsewhere');
    await tap(page, 'Copy your words');
    await visible(page.getByText('Copied.'));
    assert.equal(await page.evaluate(() => copied), words);
    await page.waitForTimeout(2000);
    assert.deepEqual(await sent(), []);
    await page.getByRole('button', { name: 'Dismiss' }).click();
    await tap(page, 'Close');
    await tap(page, 'Discard changes');
    assert.equal(await top(page).locator('.pending').count(), 0);
  };
  // Changed before it is sent.
  await edit(/^Porridge with banana, /, 'Porridge, two bowls');
  await elsewhere(page, 'Porridge with banana', { name: 'Porridge and nuts', nutrition: { kcal: 999 } });
  assert.equal(await rewritten(page).inputValue(), 'Porridge, two bowls');
  await tap(page, 'Estimate again');
  await refused(changed, 'Porridge, two bowls');
  await visible(button(page, /^Porridge and nuts, .*999 kilocalories/));
  // Changed while it asks about numbers changed by hand.
  await edit(/^Porridge and nuts, /, 'Porridge, three bowls');
  await field(page, 'Calories').fill('1');
  await tap(page, 'Estimate again');
  await visible(button(page, 'Replace and estimate'));
  await elsewhere(page, 'Porridge and nuts', { nutrition: { kcal: 888 } });
  await tap(page, 'Replace and estimate');
  await refused(changed, 'Porridge, three bowls');
  await visible(button(page, /^Porridge and nuts, .*888 kilocalories/));
  // Deleted before it is sent.
  await edit(/^Porridge and nuts, /, 'Porridge, four bowls');
  await elsewhere(page, 'Porridge and nuts', null);
  await tap(page, 'Estimate again');
  await refused('This meal was deleted on another device, so nothing was sent. Copy your words if you want to add it again.', 'Porridge, four bowls');
  assert.equal(await button(page, /^Porridge/).count(), 0);
  // The latest numbers can be estimated again once they have been seen.
  await elsewhere(page, 'Flat white', { source: 'estimate', nutrition: { kcal: 222 } });
  await edit(/^Flat white, .*222 kilocalories/, 'Large flat white');
  await tap(page, 'Estimate again');
  await visible(button(page, /^Large flat white, about 471/));
  assert.equal((await sent()).length, 1);
}

// Once the sheet has closed, a change from another device still wins. The words
// stay beside it, whatever else is being written.
async function lateConflicts(page) {
  const sent = await watchMeals(page);
  await page.evaluate(() => { navigator.clipboard.writeText = async text => { window.copied = text; }; });
  await tap(page, 'Food');
  await tap(page, 'Use my location');
  await see(page, 'Use your location?');
  await tap(page, 'Use my location');
  await visible(button(page, 'Use my location').and(page.locator('[aria-pressed=true]')));
  await meal(page).fill('Half a pizza');
  await tap(page, 'Add more detail');
  await field(page, 'More detail').fill('Thin crust');
  await top(page).locator('.macros').click();
  const draft = async () => {
    assert.equal(await meal(page).inputValue(), 'Half a pizza');
    assert.equal(await field(page, 'More detail').inputValue(), 'Thin crust');
    assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem('burnout.preview.1.draft'))), ['Half a pizza', 'Thin crust']);
  };
  const changed = 'This meal was changed on another device, so your estimate didn’t replace it. Copy your words if you still need them.';
  const deleted = 'This meal was deleted on another device, so your estimate didn’t bring it back. Copy your words if you want to add it again.';
  const waiting = top(page).locator('.pending');
  for (const [what, name, change] of [
    ['location_read', 'Porridge with banana', { name: 'Porridge and nuts', nutrition: { kcal: 999 } }],
    ['location_read', 'Chicken wrap and a side salad', null],
    ['/nutrition/estimate', 'Flat white', { nutrition: { kcal: 333 } }],
    ['/nutrition/estimate', 'Greek yoghurt, honey', null],
  ]) {
    const early = what === 'location_read', words = name + ':\n\n  twice as much';
    await elsewhere(page, name, { source: 'estimate' });
    const before = (await sent()).length, looks = await page.evaluate(() => places.length);
    // The last known location has to be too old to use again.
    await page.clock.setFixedTime(await page.evaluate(() => Date.now() + 16 * 60000));
    await tap(page, new RegExp('^' + name + ', '));
    await tap(page, 'Edit and estimate again');
    await rewrite(page, words);
    const release = await hold(page, what);
    await tap(page, 'Estimate again');
    await see(page, 'Working it out…');
    await elsewhere(page, name, change);
    // What arrived is in sight even before the estimate gives up.
    const row = button(page, new RegExp('^' + (change?.name || name) + ', .*' + (change?.nutrition.kcal || '') + ' kilocalories'));
    if (change) await visible(row); else assert.equal(await row.count(), 0);
    assert.equal((await sent()).length, before);
    await release();
    await see(page, change ? changed : deleted);
    await page.waitForTimeout(1900);
    assert.equal(await page.evaluate(() => places.length), looks + 1);
    assert.equal((await sent()).length, before + (early ? 0 : 1), 'Estimates used after ' + what);
    // Nothing anyone does elsewhere takes it away.
    await top(page).locator('.macros').click();
    await tap(page, 'You');
    await tap(page, 'Food');
    await page.clock.setFixedTime(await page.evaluate(() => Date.now() + 60000));
    await see(page, change ? changed : deleted);
    assert.equal(await waiting.count(), 1);
    assert.equal(await waiting.locator('> span').innerText(), words);
    assert.equal(await button(page, 'Try again').count(), 0);
    if (change) {
      await visible(row);
      const order = await names(page), at = order.indexOf(change.name || name);
      assert.equal(order[at + 1], words, 'Not beside its meal');
    } else assert.equal(await row.count(), 0);
    await draft();
    for (const colorScheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme });
      await visible(theme(page, colorScheme));
      await layout(page, 'late conflict in ' + colorScheme);
      await readable(button(page, 'Copy your words'), 'Copy your words in ' + colorScheme);
    }
    await tap(page, 'Copy your words');
    await visible(page.getByText('Copied.'));
    assert.equal(await page.evaluate(() => copied), words);
    assert.equal(await waiting.count(), 1, 'Copying took it away');
    await tap(page, 'Remove');
    assert.equal(await waiting.count(), 0);
    if (change) await visible(row); else assert.equal(await row.count(), 0);
    await draft();
  }
}

// What was sent is what was there when it was sent, however long someone thinks
// about the permission and whatever another tab writes in the meantime.
async function permission(open) {
  const page = await open('?demo=1');
  const sent = await watchMeals(page);
  const other = await open('?demo=1', { beside: page });
  await tap(other, 'Food');
  const stored = () => page.evaluate(() => JSON.parse(localStorage.getItem('burnout.preview.1.draft')));
  const refuse = async () => {
    await tap(page, 'You');
    await top(page).getByRole('switch', { name: 'Meal estimates and web search', checked: true }).click();
    await visible(top(page).getByRole('switch', { name: 'Meal estimates and web search', checked: false }));
    await tap(page, 'Food');
  };
  const write = async (page, words, detail) => {
    await meal(page).fill(words);
    // A draft with more detail folds that away until someone comes back to it.
    await meal(page).click();
    if (await button(page, 'Add more detail').count()) await tap(page, 'Add more detail');
    await visible(field(page, 'More detail'));
    await field(page, 'More detail').fill(detail);
    await top(page).locator('.macros').click();
  };
  const ask = async () => {
    await send(page).click();
    await see(page, 'Allow meal estimates?');
  };
  const holds = async (words, detail) => {
    await page.waitForFunction(words => document.querySelector('.composer textarea').value === words, words);
    // Also from under the question.
    assert.equal(await page.locator('.composer label.field input').inputValue(), detail);
    assert.deepEqual(await stored(), words ? [words, detail] : null);
  };
  const last = async () => { const all = await sent(), { text, detail, image } = all.at(-1); return [all.length, text, detail, !!image]; };
  // The other tab writes, and this one shows that under the question.
  await refuse();
  await write(page, 'Grilled wrap', 'Large');
  await ask();
  await write(other, 'Unfinished soup', 'With cream');
  await holds('Unfinished soup', 'With cream');
  assert.deepEqual(await sent(), []);
  await tap(page, 'Allow');
  await visible(food(page, 'Grilled wrap'));
  assert.deepEqual(await last(), [1, 'Grilled wrap', 'Large', false]);
  await holds('Unfinished soup', 'With cream');
  assert.equal(await food(page, 'Unfinished soup').count(), 0);
  await layout(page, 'a draft from another tab');
  // With a photo of its own it does not follow, but still erases nothing.
  await refuse();
  await write(page, 'Falafel wrap', 'Small');
  await tap(page, 'Add a photo');
  await top(page).getByLabel('Choose photo').setInputFiles({ name: 'meal.png', mimeType: 'image/png', buffer: pixel });
  await visible(button(page, 'Remove photo'));
  await ask();
  await write(other, 'Unfinished stew', 'With beans');
  await page.waitForFunction(() => localStorage.getItem('burnout.preview.1.draft').includes('beans'));
  assert.equal(await page.locator('.composer textarea').inputValue(), 'Falafel wrap');
  await tap(page, 'Allow');
  await visible(food(page, 'Falafel wrap'));
  assert.deepEqual(await last(), [2, 'Falafel wrap', 'Small', true]);
  await holds('Unfinished stew', 'With beans');
  assert.equal(await button(page, 'Remove photo').count(), 0);
  // Closing the question sends nothing, and the next try sends what is there then.
  await refuse();
  await ask();
  await tap(page, 'Close');
  await write(page, 'Finished stew', 'No beans');
  await page.waitForTimeout(300);
  assert.equal((await sent()).length, 2);
  await ask();
  await tap(page, 'Allow');
  await visible(food(page, 'Finished stew'));
  assert.deepEqual(await last(), [3, 'Finished stew', 'No beans', false]);
  await page.waitForFunction(() => document.querySelector('.composer textarea').value === '');
  assert.equal(await stored(), null);
}

// Entries from before the words had a clear end keep every line.
async function oldWording(page) {
  const sent = await watchMeals(page);
  await page.evaluate(() => { navigator.clipboard.writeText = async text => { window.copied = text; }; });
  await tap(page, 'Food');
  const note = 'Saved by an earlier version, so this can include what the estimate assumed. Check the lines before estimating again.';
  const shown = top(page).locator('.wrote p').first();
  let done = 0;
  const noted = () => visible(top(page).getByText(note, { exact: true }).filter({ visible: true }));
  for (const [name, words] of [['Porridge with banana', 'Two eggs\ntoast\nOne serving'], ['Flat white', 'Breakfast:\n\n  flat white\n\nlarge\nWhole milk']]) {
    await elsewhere(page, name, { source: 'estimate', detail: 'You wrote: ' + words });
    await tap(page, new RegExp('^' + name + ', '));
    assert.equal(await shown.textContent(), words);
    await noted();
    await layout(page, 'words of an earlier version');
    await tap(page, 'Copy');
    await visible(page.getByText('Copied.'));
    assert.equal(await page.evaluate(() => copied), words);
    await tap(page, 'Edit and estimate again');
    await visible(rewritten(page));
    assert.equal(await rewritten(page).inputValue(), words);
    await noted();
    await layout(page, 'editing words of an earlier version');
    // Without the assumption, the next version of it is certain.
    const mine = words.slice(0, words.lastIndexOf('\n'));
    await rewrite(page, mine);
    await page.evaluate(() => { window.title = 'Eaten'; });
    await tap(page, 'Estimate again');
    await see(page, 'Working it out…');
    await top(page).locator('.pending').waitFor({ state: 'detached' });
    await top(page).getByRole('button', { name: /^Eaten, about 471/ }).nth(done++).click();
    assert.equal(await shown.textContent(), mine);
    assert.equal(await top(page).getByText(note).count(), 0);
    await see(page, 'One large wrap. Grilled, not fried');
    await tap(page, 'Close');
    assert.equal((await sent()).at(-1).text, mine);
  }
  // The name was left out of the detail when it already said the same.
  await elsewhere(page, 'Chicken wrap and a side salad', { name: 'Grilled wrap', detail: 'Fresh tortilla\nOne large wrap. Grilled, not fried' });
  const all = 'Grilled wrap\nFresh tortilla\nOne large wrap. Grilled, not fried';
  await tap(page, /^Grilled wrap, /);
  assert.equal(await shown.textContent(), all);
  await noted();
  await layout(page, 'an unchanged name of an earlier version');
  await tap(page, 'Copy');
  await visible(page.getByText('Copied.'));
  await page.waitForFunction(all => copied === all, all);
  await tap(page, 'Edit and estimate again');
  await visible(rewritten(page));
  assert.equal(await rewritten(page).inputValue(), all);
  await noted();
  assert.equal(await top(page).getByText('The photo wasn’t kept, so say what was in it.').count(), 0);
  await rewrite(page, 'Grilled wrap\nFresh tortilla');
  await page.evaluate(() => { window.title = 'Grilled wrap'; });
  await tap(page, 'Estimate again');
  await tap(page, /^Grilled wrap, about 471/);
  assert.equal((await sent()).at(-1).text, 'Grilled wrap\nFresh tortilla');
  await see(page, 'What you wrote');
  assert.equal(await shown.textContent(), 'Grilled wrap\nFresh tortilla');
  assert.equal(await top(page).getByText(note).count(), 0);
  await tap(page, 'Close');
  // A single line was never in doubt.
  await elsewhere(page, 'Greek yoghurt, honey', { source: 'estimate', detail: 'You wrote: yoghurt n honey' });
  await tap(page, /^Greek yoghurt, honey, /);
  assert.equal(await shown.textContent(), 'yoghurt n honey');
  assert.equal(await top(page).getByText(note).count(), 0);
}

// Signing out says so before it deletes words that exist nowhere else.
async function signOut(page) {
  const stored = () => page.evaluate(() => JSON.parse(localStorage.getItem('burnout.preview.1.draft')));
  const ask = async () => {
    await tap(page, 'You');
    await tap(page, /^Sam Rivera\s*sam@example\.com/);
    await tap(page, 'Sign out');
  };
  const warning = 'You have a meal you haven’t finished. It’s only on this device, so signing out deletes it for good. Go back to send it first.';
  await ask();
  await see(page, 'Everything is saved to your account. It will be removed from this phone until you sign in again.');
  assert.equal(await top(page).getByText(warning).count(), 0);
  await tap(page, 'Stay signed in');
  await tap(page, 'Back');
  await tap(page, 'Food');
  await meal(page).fill('Half a pizza');
  await tap(page, 'Add more detail');
  await field(page, 'More detail').fill('Thin crust');
  await ask();
  await see(page, warning);
  await see(page, 'Everything else is saved to your account. It will be removed from this phone until you sign in again.');
  await visible(button(page, 'Sign out and delete draft'));
  await layout(page, 'signing out with a draft');
  await tap(page, 'Stay signed in');
  await tap(page, 'Back');
  await tap(page, 'Food');
  assert.equal(await meal(page).inputValue(), 'Half a pizza');
  assert.equal(await field(page, 'More detail').inputValue(), 'Thin crust');
  assert.deepEqual(await stored(), ['Half a pizza', 'Thin crust']);
  // A detail alone counts, and so does a meal still waiting in the diary.
  await meal(page).fill('');
  await ask();
  await see(page, warning);
  await tap(page, 'Stay signed in');
  await tap(page, 'Back');
  await tap(page, 'Food');
  await tap(page, 'Discard draft');
  await compose(page, 'fail');
  await see(page, 'Estimates aren’t available right now.');
  await ask();
  await see(page, warning);
  await tap(page, 'Stay signed in');
  await tap(page, 'Back');
  await tap(page, 'Food');
  await tap(page, 'Remove');
  // Confirmed, the next person finds nothing.
  await meal(page).fill('Half a pizza');
  await tap(page, 'Add more detail');
  await field(page, 'More detail').fill('Thin crust');
  await ask();
  await tap(page, 'Sign out and delete draft');
  await visible(button(page, 'Email me a code'));
  assert.equal(await stored(), null);
  await guest(page);
  await tap(page, 'Food');
  assert.equal(await meal(page).inputValue(), '');
  assert.equal(await stored(), null);
}

// Tabs share one draft. An older one follows, and never brings back its own.
async function tabs(open) {
  const old = await open('?demo=1');
  // Cut off from the other tab, as a browser does with a tab it has put to sleep.
  await old.evaluate(() => {
    window.asleep = true;
    addEventListener('storage', event => { if (window.asleep) event.stopImmediatePropagation(); }, true);
  });
  const fresh = await open('?demo=1', { beside: old });
  const stored = page => page.evaluate(() => JSON.parse(localStorage.getItem('burnout.preview.1.draft')));
  const holds = async (page, words, detail) => {
    await page.waitForFunction(words => document.querySelector('.composer textarea').value === words, words);
    assert.equal(await field(page, 'More detail').inputValue(), detail);
  };
  await tap(fresh, 'Food');
  await meal(fresh).fill('Half a pizza');
  await tap(fresh, 'Add more detail');
  await field(fresh, 'More detail').fill('Thin crust');
  await top(fresh).locator('.macros').click();
  // Opened for the first time, the old tab neither erases nor misses it.
  await tap(old, 'Food');
  await holds(old, 'Half a pizza', 'Thin crust');
  await old.waitForTimeout(300);
  assert.deepEqual(await stored(old), ['Half a pizza', 'Thin crust']);
  // Nor when it comes back to a diary it had open.
  await tap(old, 'Train');
  await meal(fresh).fill('A whole pizza');
  await top(fresh).locator('.macros').click();
  await tap(old, 'Food');
  await holds(old, 'A whole pizza', 'Thin crust');
  assert.deepEqual(await stored(old), ['A whole pizza', 'Thin crust']);
  // Awake, it follows while in sight, also when the draft is gone.
  await old.evaluate(() => { window.asleep = false; });
  await meal(fresh).fill('Two pizzas');
  await top(fresh).locator('.macros').click();
  await holds(old, 'Two pizzas', 'Thin crust');
  await tap(fresh, 'Discard draft');
  await holds(old, '', '');
  assert.equal(await stored(old), null);
  // What is being typed is not taken away, and the last one to type is kept.
  await meal(old).fill('Soup');
  await meal(old).focus();
  await fresh.evaluate(() => localStorage.setItem('burnout.preview.1.draft', '["Elsewhere",""]'));
  await old.waitForTimeout(300);
  assert.equal(await meal(old).inputValue(), 'Soup');
  await meal(old).fill('Soup and bread');
  await holds(fresh, 'Soup and bread', '');
  assert.deepEqual(await stored(fresh), ['Soup and bread', '']);
}

// Going back never leaves the focus on a button that is off.
async function goBack(page) {
  await quota(page, { used: 19 });
  const release = await hold(page);
  await tap(page, 'Food');
  await compose(page, 'Tea');
  await see(page, 'Working it out…');
  await tap(page, /^Porridge with banana, /);
  await field(page, 'Calories').fill('401');
  await tap(page, 'Edit and estimate again');
  const ask = async words => {
    await rewritten(page).fill(words);
    await tap(page, 'Estimate again');
    await page.waitForFunction(() => document.activeElement.innerText === 'Go back');
  };
  const landed = async name => {
    await page.waitForFunction(name => (document.activeElement.ariaLabel || document.activeElement.innerText) === name, name);
    // Still there once everything has folded.
    await page.waitForTimeout(600);
    assert.deepEqual(await page.evaluate(() => {
      const el = document.activeElement;
      return [el.ariaLabel || el.innerText, el.disabled, el.checkVisibility({ visibilityProperty: true }), !!el.closest('[inert]'), !!el.closest('.layer:not(.covered) [role=dialog]')];
    }), [name, false, true, false, true]);
  };
  await ask('Porridge, two bowls');
  await tap(page, 'Go back');
  await landed('Estimate again');
  // Cleared while it asks.
  await ask('Porridge, two bowls');
  await rewritten(page).fill('');
  assert.ok(await button(page, 'Replace and estimate').isDisabled());
  await tap(page, 'Go back');
  await landed('What to estimate');
  assert.ok(await button(page, 'Estimate again').isDisabled());
  // The other meal takes the last estimate of the day while it asks.
  await ask('Porridge, two bowls');
  await quota(page, { used: 20 });
  await release();
  await page.waitForFunction(() => [...document.querySelectorAll('button')].find(b => b.innerText === 'Replace and estimate').disabled);
  await button(page, 'Go back').focus();
  await page.keyboard.press('Enter');
  await landed('What to estimate');
  assert.ok(await button(page, 'Estimate again').isDisabled());
  assert.equal(await rewritten(page).inputValue(), 'Porridge, two bowls');
}

const cases = {
  'quota-320': async open => quotaFits(await open('?demo=1', { width: 320, height: 568 }), [100, 130]),
  'quota-large': async open => quotaFits(await open('?demo=1', { width: 320, height: 568, colorScheme: 'dark' }), [150, 200]),
  'quota-390': async open => quotaFits(await open('?demo=1'), [100, 150]),
  'last-estimate-light': async open => lastEstimate(await open('?demo=1')),
  'last-estimate-dark': async open => lastEstimate(await open('?demo=1', { colorScheme: 'dark' })),
  'unknown-quota': unknownQuota,
  rewriting: async open => rewriting(await open('?demo=1')),
  'rewriting-320': async open => rewriting(await open('?demo=1', { width: 320, height: 568, colorScheme: 'dark' })),
  wording: async open => wording(await open('?demo=1')),
  folding: async open => folding(await open('?demo=1', { motion: true })),
  'folding-calm': async open => folding(await open('?demo=1')),
  'add-again': async open => addAgain(await open('', { motion: true })),
  'in-place': async open => inPlace(await open('?demo=1', { width: 320, height: 568 })),
  visits: async open => visits(await open('?demo=1', { motion: true })),
  'draft-storage': async open => draftStorage(await open()),
  clipboard: async open => clipboard(await open('?demo=1')),
  actions: async open => actions(await open('?demo=1'), true),
  'actions-plain': async open => actions(await open('?demo=1'), false),
  conflicts: async open => conflicts(await open('?demo=1', { width: 320, height: 568 })),
  'old-wording': async open => oldWording(await open('?demo=1', { width: 320, height: 568, colorScheme: 'dark' })),
  'late-conflicts': async open => lateConflicts(await open('?demo=1')),
  'late-conflicts-320': async open => lateConflicts(await open('?demo=1', { width: 320, height: 568 })),
  permission,
  'sign-out': async open => signOut(await open('?demo=1', { width: 320, height: 568 })),
  tabs,
  'go-back': async open => goBack(await open('?demo=1', { motion: true })),
  'go-back-calm': async open => goBack(await open('?demo=1')),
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
  drafts: async open => drafts(await open('?demo=1')),
  photos: async open => photos(await open('?demo=1')),
  unfold: async open => unfold(await open('?demo=1', { motion: true })),
  star: async open => star(await open('?demo=1', { motion: true })),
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
