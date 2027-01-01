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
      if (el.scrollWidth > el.clientWidth + 1) failures.push(['wider than the screen', el.className, el.scrollWidth, el.clientWidth]);
    }
    const shown = el => el.checkVisibility({ visibilityProperty: true, opacityProperty: true });
    const called = el => `${el.className || el.tagName} "${(el.ariaLabel || el.innerText || '').replace(/\s+/g, ' ').slice(0, 30)}"`;

    // Rounded surfaces need air between them. Bars that float over the page
    // are compared among themselves only.
    const floating = '.stick,.composer,.finder,.tabs';
    const cards = [...root.querySelectorAll('*')].filter(el => {
      const style = getComputedStyle(el), box = el.getBoundingClientRect();
      return parseFloat(style.borderTopLeftRadius) >= 12 && !/^rgba\(.*, 0\)$/.test(style.backgroundColor)
        && box.width > 40 && box.height > 30 && shown(el) && !el.closest('.seg button,.chips,.graph,.boxes,.scrim');
    });
    for (const a of cards) for (const b of cards) {
      if (a.contains(b) || b.contains(a) || a.closest(floating) !== b.closest(floating)) continue;
      const [p, q] = [a.getBoundingClientRect(), b.getBoundingClientRect()];
      const beside = Math.min(p.right, q.right) - Math.max(p.left, q.left) > 20;
      const gap = q.top - p.bottom;
      if (beside && gap > -2 && gap < 9.5) failures.push(['stuck together', called(a), called(b), gap]);
    }

    // Controls stay clear of the clock and the home indicator, however far
    // the page is scrolled.
    const inset = side => parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--safe-' + side)) || 0;
    const [ceiling, floor] = [inset('top'), innerHeight - inset('bottom')];
    const scroller = root.querySelector(scrollers);
    const controls = [...root.querySelectorAll('button,input,textarea,summary')].filter(el => shown(el) && !el.matches('.scrim,.file input'));
    const before = scroller?.scrollTop ?? 0;
    const open = document.documentElement.classList.contains('kb');
    for (const [edge, to] of [['clock', 0], ['home indicator', 1e6]]) {
      if (scroller) scroller.scrollTop = to;
      for (const el of controls) {
        const box = el.getBoundingClientRect();
        if (edge === 'clock' ? box.top < ceiling - 1 && box.bottom > 0 : !open && box.bottom > floor + 1 && box.top < innerHeight) {
          failures.push(['under the ' + edge, called(el)]);
        }
      }
    }
    if (scroller) scroller.scrollTop = before;
    return failures;
  }, ui.scrollers);
  assert.deepEqual(failures, [], name);
}

export async function checkKeyboard(page) {
  // Nothing of the pad may touch the keyboard: its outline and round corners
  // would be cut off.
  await page.waitForFunction(selector => {
    const edge = innerHeight - parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--keyboard'));
    return document.querySelector(selector).getBoundingClientRect().bottom <= edge - 7.5;
  }, ui.pad);
  for (const control of [meal(page), send(page)]) {
    assert.ok(await control.evaluate(el => {
      const r = el.getBoundingClientRect();
      const bottom = innerHeight - parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--keyboard'));
      const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
      return r.y >= 0 && r.bottom <= bottom + 1 && el.contains(hit);
    }), 'Food composer covered by keyboard');
  }
}

// The pad unfolds from the dock and takes the place of the tabs.
export async function openPad(page) {
  if (!await page.locator(ui.pad).count()) await button(page, /^(Add food|Continue food draft)$/).click();
  await visible(meal(page));
}

export async function foldPad(page) {
  await button(page, 'Cancel').click();
  await visible(page.locator(ui.addFood));
}

export async function compose(page, name) {
  await openPad(page);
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

// Everyone new is asked for their body and goal. Most tests are not about that.
export async function skipPlan(page) {
  await see(page, 'What’s your goal?');
  await tap(page, 'Skip for now');
  await visible(button(page, 'Pick another move'));
}

export async function guest(page) {
  await tap(page, 'Continue without an account');
  await skipPlan(page);
}

// Builds without an account service open with this button instead.
export async function begin(page) {
  await tap(page, 'Get started');
  await skipPlan(page);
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
    // ONLY=diary,journal runs just those, for work on one screen.
    const only = process.env.ONLY?.split(',');
    // PART=1/2 runs every second case, so two machines share the work.
    const [part, parts] = (process.env.PART || '1/1').split('/').map(Number);
    assert.ok(part >= 1 && part <= parts, 'PART has to look like 1/2');
    for (const [name, run] of Object.entries(cases).filter(([name], i) => i % parts === part - 1 && (!only || only.includes(name)))) {
      const pages = [], errors = [], log = [];
      const began = Date.now();
      let status = 'failed';
      async function open(query = '', { width = 390, height = 844, colorScheme = 'light', motion = false, beside = null } = {}) {
        // A second tab beside another page shares its storage.
        const context = beside?.context() || await browser.newContext({
          viewport: { width, height }, deviceScaleFactor: 2, hasTouch: true, isMobile: true,
          locale: 'en-GB', timezoneId: 'UTC', colorScheme, reducedMotion: motion ? 'no-preference' : 'reduce',
        });
        const page = await context.newPage();
        pages.push(page);
        page.setDefaultTimeout(10000);
        // Headless Chromium has no notch. Give every page the insets of a phone,
        // so nothing can pass by sitting under the clock.
        await page.addInitScript(([top, bottom]) => addEventListener('DOMContentLoaded', () => {
          const style = document.createElement('style');
          style.textContent = `:root { --safe-top: ${top}px; --safe-bottom: ${bottom}px; }`;
          document.head.append(style);
        }), height === 568 ? [20, 0] : [59, 34]);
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
        await Promise.all([...new Set(pages.map(page => page.context()))].map(context => context.close().catch(console.error)));
      }
    }
  } finally {
    await browser.close();
  }
}
