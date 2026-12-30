import assert from 'node:assert/strict';
import { appendFile, mkdir, writeFile } from 'node:fs/promises';
import { chromium } from 'playwright-core';
import { button, field, food, meal, send, top, ui } from './selectors.mjs';
export { button, field, food, top };

const dist = new URL('../../crates/ui/dist/', import.meta.url);
export const visible = locator => locator.waitFor({ state: 'visible' });
export const see = (page, text) => visible(top(page).getByText(text, { exact: true }).first());
export const state = page => page.evaluate(() => JSON.parse(localStorage.burnout));

export async function tap(page, name) {
  // Centre controls on the scrollable surface, clear of sticky bars. Playwright
  // also hit-tests every actual click, including on the smallest viewport.
  const control = button(page, name);
  await center(control);
  await control.click();
}

async function center(control) {
  await visible(control);
  await control.evaluate(el => el.scrollIntoView({ block: 'center', inline: 'nearest', behavior: 'instant' }));
}

export async function layout(page, name) {
  await visible(top(page));
  const failures = await top(page).evaluate(async (root, scrollers) => {
    await document.fonts.ready;
    await Promise.allSettled(root.getAnimations().filter(a => a.effect.getTiming().iterations !== Infinity)
      .map(a => a.finished));
    const failures = [];
    for (const el of [document.documentElement, root, ...root.querySelectorAll(scrollers)]) {
      if (el.scrollWidth > el.clientWidth + 1) failures.push([el.className, el.scrollWidth, el.clientWidth]);
    }
    return failures;
  }, ui.scrollers);
  assert.deepEqual(failures, [], name + ' horizontal overflow');
}

export async function checkKeyboard(page) {
  for (const control of [meal(page), send(page)]) {
    assert.ok(await control.evaluate(el => {
      const r = el.getBoundingClientRect();
      const bottom = innerHeight - parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--keyboard'));
      const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
      return r.y >= 0 && r.bottom <= bottom + 1 && el.contains(hit);
    }), 'Food composer covered by keyboard');
  }
}

export async function compose(page, name) {
  await meal(page).fill(name);
  await send(page).click();
}

export async function addFood(page, name, calories) {
  await compose(page, name);
  await see(page, 'Add food');
  await field(page, 'Calories').fill(String(calories));
  await tap(page, 'Add to diary');
  await visible(food(page, name));
}

export async function guest(page) {
  await tap(page, 'Continue without an account');
  await visible(button(page, 'Pick another move'));
}

// A first sign-in asks for a name. Everyone else goes straight to their diary.
export async function introduce(page, first, last) {
  await see(page, 'What’s your name?');
  await top(page).getByLabel('First name').fill(first);
  await top(page).getByLabel('Last name').fill(last);
  await tap(page, 'Continue');
}

export async function start(page) {
  await tap(page, 'Pick another move');
  await see(page, 'Pick a move');
  await top(page).getByRole('searchbox').fill('squat');
  await tap(page, /^Squat\b/);
  await visible(button(page, /^Log set/));
}

// Each case owns its contexts. A regression in one flow must not suppress
// unrelated failures, logs or screenshots in the same CI job.
export async function suite(cases, origin = null, audit = null) {
  const out = origin ? 'artifacts/full-stack' : 'artifacts/browser';
  await mkdir(out, { recursive: true });
  const browser = await chromium.launch();
  try {
    for (const [name, run] of Object.entries(cases)) {
      const pages = [], errors = [], log = [];
      const began = Date.now();
      let status = 'failed';
      async function open(query = '', { width = 390, height = 844, colorScheme = 'light', motion = false } = {}) {
        const page = await browser.newPage({
          viewport: { width, height }, deviceScaleFactor: 2, hasTouch: true, isMobile: true,
          locale: 'en-GB', timezoneId: 'UTC', colorScheme, reducedMotion: motion ? 'no-preference' : 'reduce',
        });
        pages.push(page);
        page.setDefaultTimeout(10000);
        page.on('pageerror', e => errors.push(e.stack || e.message));
        page.on('crash', () => errors.push('Renderer crashed'));
        page.on('console', m => {
          if (['warning', 'error'].includes(m.type())) log.push(m.text().slice(0, 400));
        });
        if (!origin) {
          await page.route('http://localhost/**', route => {
            const path = new URL(route.request().url()).pathname.slice(1) || 'index.html';
            if (path.startsWith('v1/')) return route.fulfill({ status: 404 });
            if (path === 'favicon.ico') return route.fulfill({ status: 204 });
            return route.fulfill({ path: new URL(path, dist).pathname });
          });
          await page.clock.setFixedTime(new Date('2026-12-29T18:00:00Z'));
        }
        // Account discovery can replace the initial form. Let the signed-out
        // response arrive before filling the email field in a fresh context.
        await Promise.all([
          origin && page.waitForResponse(r => r.url() === origin + 'v1/me').then(r => r.finished()),
          page.goto((origin || 'http://localhost/') + query),
        ]);
        await visible(top(page));
        return page;
      }
      try {
        console.log('Running', name);
        await run(open);
        if (audit) for (const page of pages) await audit(page);
        assert.deepEqual(errors, [], 'Uncaught browser errors');
        status = 'passed';
      } catch (error) {
        process.exitCode = 1;
        console.error('::error::' + name + ' failed', error);
        await writeFile(out + '/' + name + '.txt', [error.stack, ...errors, ...log].join('\n'));
        await Promise.all(pages.map((page, i) =>
          page.screenshot({ path: out + '/' + name + '-' + i + '.png', timeout: 4000 }).catch(console.error)));
      } finally {
        await appendFile(out + '/cases.txt', name + ' ' + status + ' (' + (Date.now() - began) + ' ms)\n');
        await Promise.all(pages.map(page => page.close().catch(console.error)));
      }
    }
  } finally {
    await browser.close();
  }
}
