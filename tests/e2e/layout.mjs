import assert from 'node:assert/strict';
import { graph, top, ui } from './selectors.mjs';
import { visible } from './web.mjs';

// Use the panel's computed base colour. Decorative gradients and the device's
// page background are not the reference colour for Sunrise's text palette.
export async function contrast(page, screen) {
  const panel = top(page).locator(ui.panel).filter({ visible: true });
  await visible(panel);
  const results = await panel.evaluate(async panel => {
    await document.fonts.ready;
    const ctx = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
    function luminance() {
      const [r, g, b] = Array.from(ctx.getImageData(0, 0, 1, 1).data, v => {
        const c = v / 255;
        return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    }
    const background = getComputedStyle(panel).backgroundColor;
    const walker = document.createTreeWalker(panel, NodeFilter.SHOW_TEXT);
    const results = [];
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const el = node.parentElement;
      const label = node.textContent.trim();
      if (!label || !el.checkVisibility({ visibilityProperty: true })) continue;
      const style = getComputedStyle(el);
      const size = parseFloat(style.fontSize);
      const minimum = size >= 24 || (size >= 14 * 4 / 3 && Number(style.fontWeight) >= 700) ? 3 : 4.5;
      ctx.globalAlpha = 1;
      ctx.clearRect(0, 0, 1, 1);
      ctx.fillStyle = background;
      ctx.fillRect(0, 0, 1, 1);
      // The chosen segment sits on the part that slides, not on the panel.
      const chosen = el.closest('[aria-pressed=true]')?.closest('.seg');
      if (chosen) {
        ctx.fillStyle = getComputedStyle(chosen, '::before').backgroundColor;
        ctx.fillRect(0, 0, 1, 1);
      }
      const base = luminance();
      for (let ancestor = el; ancestor !== panel; ancestor = ancestor.parentElement) {
        ctx.globalAlpha *= Number(getComputedStyle(ancestor).opacity);
      }
      ctx.fillStyle = style.color;
      ctx.fillRect(0, 0, 1, 1);
      const text = luminance();
      const ratio = (Math.max(base, text) + 0.05) / (Math.min(base, text) + 0.05);
      results.push({ label, background, foreground: style.color, size, ratio, minimum });
    }
    return results;
  });
  assert.ok(results.length > 0, screen + ' panel has no text');
  assert.deepEqual(results.filter(r => r.ratio < r.minimum), [], screen + ' panel contrast');
}

// One control against whatever surfaces lie behind it, seen through or not.
export async function readable(control, name, minimum = 4.5) {
  await visible(control);
  const ratio = await control.evaluate(el => {
    const ctx = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
    const light = () => {
      const [r, g, b] = Array.from(ctx.getImageData(0, 0, 1, 1).data, v => {
        const c = v / 255;
        return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    };
    const chain = [];
    for (let e = el; e; e = e.parentElement) chain.unshift(getComputedStyle(e).backgroundColor);
    for (const color of chain) { ctx.fillStyle = color; ctx.fillRect(0, 0, 1, 1); }
    const base = light();
    ctx.fillStyle = getComputedStyle(el).color;
    ctx.fillRect(0, 0, 1, 1);
    const text = light();
    return (Math.max(base, text) + 0.05) / (Math.min(base, text) + 0.05);
  });
  assert.ok(ratio >= minimum, name + ' has a contrast of ' + ratio.toFixed(2));
}

export async function logLayout(page) {
  const issues = await top(page).evaluate((root, ui) => {
    const elements = [root.querySelector(ui.panel), ...root.querySelectorAll(ui.dial), root.querySelector(ui.logButton)];
    if (elements.length !== 4 || elements.includes(null)) return ['Expected rest, two dials and Log set'];
    const names = ['rest', 'weight', 'reps', 'log'];
    const issues = [];
    const rects = elements.map(el => el.getBoundingClientRect());
    for (const [i, r] of rects.entries()) {
      if (!r.width || !r.height || r.y < -1 || r.bottom > innerHeight + 1) issues.push(names[i] + ' clipped');
      for (let j = 0; j < i; j++) {
        const other = rects[j];
        if (r.top < other.bottom && r.bottom > other.top && r.left < other.right && r.right > other.left) {
          issues.push(names[i] + ' overlaps ' + names[j]);
        }
      }
      for (const control of elements[i].matches('button') ? [elements[i]] : elements[i].querySelectorAll('button,input')) {
        const box = control.getBoundingClientRect();
        if (!control.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2))) {
          issues.push('Covered ' + (control.ariaLabel || control.innerText));
        }
      }
    }
    return issues;
  }, ui);
  assert.deepEqual(issues, [], 'Log controls at ' + page.viewportSize().width + 'px');
}

export async function checkGraph(page) {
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
    const level = !sets ? 0 : sets <= 4 ? 1 : sets <= 9 ? 2 : sets <= 15 ? 3 : 4;
    if (levels.has(level)) assert.deepEqual(rgba, levels.get(level), 'Inconsistent graph intensity');
    levels.set(level, rgba);
  }
  assert.equal(levels.size, 5, 'Demo should exercise every graph intensity');
  let last = 0;
  for (const level of [0, 1, 2, 3, 4]) {
    const [r, g, b, opacity] = levels.get(level);
    assert.deepEqual([r, g, b], [255, 255, 255], 'Graph cells should all be white');
    assert.ok(opacity > last, 'Graph opacity must increase with set count at level ' + level);
    last = opacity;
  }
}
