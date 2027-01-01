import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { ai, day, theme, top, ui } from './selectors.mjs';
import { button, compose, field, foldPad, guest, layout, openPad, see, suite, tap, visible } from './web.mjs';

// Public examples only. Never photograph a real session or the test accounts.
const cases = {};
const captures = [];
for (const colorScheme of ['light', 'dark']) {
  const options = { colorScheme, motion: true };
  async function shot(page, name) {
    await visible(theme(page, colorScheme));
    // Long enough for the finish screen, the slowest to settle.
    await page.waitForTimeout(1700);
    await layout(page, name);
    const path = 'screenshots/' + colorScheme + '/' + name + '.png';
    await page.screenshot({ path: 'artifacts/' + path });
    captures.push(path);
  }
  cases['welcome-' + colorScheme] = async open => {
    const page = await open('?demo=empty', options);
    await visible(button(page, 'Email me a code'));
    await shot(page, 'welcome');
    await tap(page, 'Continue without an account');
    await top(page).getByRole('radio', { name: /^Lose weight/ }).click();
    await shot(page, 'goal');
    await tap(page, 'Continue');
    for (const [name, value] of [['Height', '178'], ['Birth year', '1994'], ['Weight', '78.5']]) await top(page).getByLabel(name, { exact: true }).fill(value);
    await shot(page, 'about-you');
    await tap(page, 'Continue');
    await see(page, 'How active are you?');
    await tap(page, 'Continue');
    await see(page, 'Your plan');
    await shot(page, 'targets');
    await page.reload();
    await guest(page);
    await shot(page, 'train-new');
    await tap(page, 'Food');
    await compose(page, 'Porridge');
    await see(page, 'Add food');
    await field(page, 'Protein').fill('8');
    await field(page, 'Carbs').fill('30');
    await field(page, /^Fat/).fill('4');
    await shot(page, 'add-food');
    await tap(page, 'Add to diary');
    await tap(page, 'You');
    await tap(page, 'Sign in or create an account');
    await field(page, 'Email').fill('sam@example.com');
    await shot(page, 'sign-in');
    await tap(page, 'Email me a code');
    await see(page, 'We sent an 8-digit code to sam@example.com.');
    await shot(page, 'code');
    await top(page).locator(ui.code).fill('01234567');
    await see(page, 'What’s your name?');
    await shot(page, 'name');
  };
  cases['train-' + colorScheme] = async open => {
    const page = await open('?demo=empty', options);
    await guest(page);
    await tap(page, /^Log Squat,/);
    await tap(page, 'Less, Reps');
    await tap(page, 'Less, Reps');
    await shot(page, 'log');
    await tap(page, /^Log set/);
    await tap(page, 'Add 15 seconds');
    await visible(button(page, 'Skip'));
    const now = await page.evaluate(() => Date.now());
    await page.clock.setFixedTime(now + 18000);
    await shot(page, 'rest');
    await page.clock.setFixedTime(now + 105000);
    await see(page, 'Ready for the next set');
    await tap(page, /^Log set 2/);
    await tap(page, 'Finish');
    await see(page, 'Workout done.');
    await shot(page, 'finish');
    await tap(page, 'Done');
    await day(page, 2).click();
    await visible(button(page, 'Edit set 2, 8 reps'));
    await shot(page, 'day');
  };
  cases['food-' + colorScheme] = async open => {
    const page = await open('?demo=1', options);
    await tap(page, 'Food');
    await shot(page, 'food');
    await openPad(page);
    await visible(ai(page, true));
    await tap(page, 'Daily estimates');
    await shot(page, 'food-limits');
    await tap(page, '17 of 20 left today');
    await tap(page, 'Add again');
    await shot(page, 'food-again');
    await tap(page, 'Close');
    await foldPad(page);
    await compose(page, 'Grilled chicken wrap');
    await visible(button(page, /^Grilled chicken wrap, about 471/));
    await shot(page, 'food-estimate');
    await tap(page, /Daily total and targets$/);
    await see(page, 'Your day');
    await shot(page, 'your-day');
  };
  cases['activity-' + colorScheme] = async open => {
    const page = await open('?demo=1', options);
    await tap(page, 'Activity');
    await visible(button(page, 'See all numbers'));
    await shot(page, 'activity');
  };
  cases['account-' + colorScheme] = async open => {
    const page = await open('?demo=1', options);
    await tap(page, 'You');
    await visible(button(page, /^Sam Rivera\s*sam@example\.com/));
    await shot(page, 'you');
    await tap(page, /^Sam Rivera\s*sam@example\.com/);
    await visible(button(page, 'Sync now'));
    await shot(page, 'account');
  };
  cases['moves-' + colorScheme] = async open => {
    const page = await open('?demo=1', options);
    await visible(button(page, 'Pick another move'));
    await shot(page, 'train');
    await tap(page, 'Moves');
    await visible(button(page, /^Squat\b/));
    await shot(page, 'moves');
    await tap(page, /^Squat\b/);
    await see(page, 'Adjust the figure');
    await shot(page, 'move-detail');
    await tap(page, 'Adjust the figure');
    await visible(button(page, 'Save'));
    await shot(page, 'figure-editor');
  };
}
await suite(cases);

const story = await readFile(new URL('../../docs/USER_STORY.md', import.meta.url), 'utf8');
const links = story.match(/screenshots\/[\w/-]+\.png/g) || [];
assert.deepEqual(captures.sort(), links.sort(), 'Screenshot artifact and walkthrough must match');
