import { theme } from './selectors.mjs';
import { button, compose, layout, see, start, suite, tap, top, visible } from './web.mjs';

// Public examples only. Never photograph a real session or the test accounts.
const cases = {};
for (const colorScheme of ['light', 'dark']) {
  const options = { colorScheme, motion: true };
  async function shot(page, name) {
    await visible(theme(page, colorScheme));
    await page.waitForTimeout(650);
    await layout(page, name);
    await page.screenshot({ path: 'artifacts/screenshots/' + colorScheme + '/' + name + '.png' });
  }
  cases['welcome-' + colorScheme] = async open => {
    const page = await open('?demo=empty', options);
    await visible(button(page, 'Continue without an account'));
    await shot(page, 'welcome');
    await tap(page, 'Create account');
    await see(page, 'Create your account');
    await shot(page, 'create-account');
  };
  cases['train-' + colorScheme] = async open => {
    const page = await open('?demo=1', options);
    await visible(button(page, 'Start workout'));
    await shot(page, 'train');
    await start(page);
    await shot(page, 'log');
    await tap(page, /^Log set/);
    await tap(page, /^Log set/);
    await visible(top(page).getByRole('timer'));
    await shot(page, 'rest');
  };
  cases['food-' + colorScheme] = async open => {
    const page = await open('?demo=1', options);
    await tap(page, 'You');
    await visible(button(page, /^sam@example\.com/));
    await shot(page, 'you');
    await tap(page, 'Food');
    await see(page, 'Estimated for you');
    await shot(page, 'food');
    await compose(page, 'Grilled chicken wrap');
    await visible(button(page, /^Grilled chicken wrap, about 471/));
    await shot(page, 'food-estimate');
  };
  cases['moves-' + colorScheme] = async open => {
    const page = await open('?demo=1', options);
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
