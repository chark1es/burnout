import assert from 'node:assert/strict';
import { day, graph, sheet, streak, ui } from './selectors.mjs';
import { button, see, state, tap, top, visible } from './web.mjs';

async function finger(page) {
  const cdp = await page.context().newCDPSession(page);
  const touch = (type, x, y) => cdp.send('Input.dispatchTouchEvent', {
    type, touchPoints: type === 'touchEnd' ? [] : [{ x, y }],
  });
  return async (x, y, toX, toY, { slow = false, during } = {}) => {
    // Wait for entrance transforms before hit-testing native touch coordinates.
    await page.waitForTimeout(400);
    await touch('touchStart', x, y);
    for (let i = 1; i <= 12; i++) {
      await touch('touchMove', x + (toX - x) * i / 12, y + (toY - y) * i / 12);
      await page.waitForTimeout(slow ? 45 : 18);
    }
    if (during) await during();
    if (slow) await page.waitForTimeout(200);
    await touch('touchEnd');
    // Includes the delayed history pop and possible guard spring-back.
    await page.waitForTimeout(650);
  };
}

async function stack(page, depth, dialogs = 0) {
  const layers = page.locator(ui.layers);
  assert.equal(await layers.count(), depth, 'Unexpected screen count');
  assert.equal(await layers.getByRole('dialog', { includeHidden: true }).count(), dialogs, 'Unexpected sheet count');
  assert.equal(await top(page).evaluate(el => el.style.transform), '', 'Swipe left a transform behind');
}

export async function gestures(page) {
  const swipe = await finger(page);
  await tap(page, 'Moves');
  // Playwright scrolls a moving row again before it clicks. Let the tab settle.
  await page.waitForTimeout(600);
  const pane = top(page).locator(ui.pane);
  const row = pane.locator(ui.move).nth(8);
  await row.evaluate(el => el.scrollIntoView({ block: 'center' }));
  const scrolled = await pane.evaluate(el => el.scrollTop);
  assert.ok(scrolled > 0, 'Need a scrolled list to test restoration');
  const lifted = async () => {
    assert.ok(await top(page).evaluate(el => el.getBoundingClientRect().x > 25), 'No interactive edge swipe');
    await visible(page.locator(ui.layers).first().locator(ui.pane));
  };
  await row.click();
  await see(page, 'Log this move');
  await swipe(5, 400, 250, 410, { during: lifted });
  await stack(page, 1);
  assert.equal(await pane.evaluate(el => el.scrollTop), scrolled);
  await visible(button(page, 'Moves').and(page.locator(ui.tab)));
  await row.click();
  await swipe(5, 400, 70, 405, { slow: true, during: lifted });
  await stack(page, 2);
  await swipe(120, 400, 330, 405);
  await stack(page, 2);
  await swipe(8, 300, 30, 560);
  await stack(page, 2);
  await page.goBack();
  await visible(button(page, 'Moves').and(page.locator(ui.tab)));
  await page.goBack();
  await visible(button(page, 'Train').and(page.locator(ui.tab)));
  const weeks = graph(page);
  const x = await weeks.evaluate(el => el.scrollLeft);
  // The panel drops into place on the way back from a screen without one.
  await page.waitForTimeout(600);
  const rect = await weeks.boundingBox();
  const y = rect.y + rect.height / 2;
  await swipe(130, y, 310, y);
  assert.ok(await weeks.evaluate(el => el.scrollLeft) < x - 20, 'Graph did not scroll sideways');

  for (const slow of [false, true]) {
    await streak(page).click();
    await see(page, 'Your streak');
    await page.waitForTimeout(400);
    const { y, height } = await sheet(page).boundingBox();
    await swipe(195, y + 20, 195, y + (slow ? 50 : height * 0.75), { slow });
    if (slow) {
      await stack(page, 2, 1);
      assert.equal(await sheet(page).evaluate(el => el.style.transform), '');
      await page.goBack();
      await visible(button(page, 'Pick another move'));
    }
    await stack(page, 1);
  }

  // The most recent workout in the demo is yesterday's 11 sets.
  await day(page, 11).last().click();
  await button(page, /^Edit set/).nth(3).click();
  await see(page, 'Edit set');
  await stack(page, 3, 1);
  await swipe(4, 500, 260, 500);
  await stack(page, 2, 1);
  await page.goBack();
  await tap(page, 'Pick another move');
  await see(page, 'Pick a move');
  await swipe(4, 500, 280, 500);
  await stack(page, 1);
  await visible(button(page, 'Pick another move'));
}

export async function editor(page) {
  const swipe = await finger(page);
  const open = async () => {
    await tap(page, 'Moves');
    await tap(page, /^Squat\b/);
    await tap(page, 'Adjust the figure');
    await visible(button(page, 'Save'));
  };
  await tap(page, 'Get started');
  await open();
  await tap(page, 'Pose 2');
  await tap(page, '+ Add pose');
  await see(page, 'Pose 3 of 3');
  const stage = top(page).locator(ui.canvas);
  await stage.evaluate(el => el.scrollIntoView({ block: 'center' }));
  // The fifth SVG handle is the near hand in anim-ui's DOTS.
  const hand = stage.locator(ui.dots).nth(4);
  const before = await hand.getAttribute('cy');
  const r = await hand.boundingBox();
  const x = r.x + r.width / 2, y = r.y + r.height / 2;
  await swipe(x, y, x - 15, y - 60);
  const changed = await hand.getAttribute('cy');
  assert.notEqual(changed, before, 'Hand did not move');
  await tap(page, 'Undo');
  assert.equal(await hand.getAttribute('cy'), before);
  await tap(page, 'Redo');
  assert.equal(await hand.getAttribute('cy'), changed);
  await tap(page, 'Play');
  await visible(button(page, 'Pause'));
  // Breathing and drift change every frame. Only the keyframes of a squat can
  // carry the head this far.
  const travel = await page.evaluate(async () => {
    const head = document.querySelector('.anim-stage [role=img] .f-band');
    const seen = [];
    for (let i = 0; i < 30; i++) { seen.push(head.getBoundingClientRect().y); await new Promise(done => setTimeout(done, 100)); }
    return Math.max(...seen) - Math.min(...seen);
  });
  assert.ok(travel > 25, 'Playback moved the head only ' + travel.toFixed(1) + ' px');
  const frames = [];
  for (let i = 0; i < 3; i++) {
    const frame = await page.waitForFunction(({ selector, frames }) => {
      const paths = [...document.querySelectorAll(selector)].map(p => p.getAttribute('d')).join(' ');
      return paths.trim() && !frames.includes(paths) && paths;
    }, { selector: ui.preview, frames });
    frames.push(await frame.jsonValue());
  }
  await swipe(5, 400, 260, 400);
  await see(page, 'Discard your changes?');
  const keep = button(page, 'Keep editing');
  assert.ok(await keep.evaluate(el => {
    const r = el.getBoundingClientRect();
    return r.top >= 0 && r.bottom <= innerHeight && el.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
  }), 'Discard prompt must be reachable without scrolling');
  await keep.click();
  await page.goBack();
  await see(page, 'Discard your changes?');
  await page.goBack();
  await keep.waitFor({ state: 'hidden' });
  await see(page, 'Pose 3 of 3');
  await tap(page, 'Save');
  await visible(button(page, 'Adjust the figure'));
  const data = await state(page);
  const id = data.exercises.find(x => x.id === 'squat').animation_id;
  const saved = data.animations.find(a => a.id === id);
  assert.equal(saved.starter, false);
  assert.equal(saved.keyframes.length, 3);
  assert.notDeepEqual(saved.keyframes[1].pose, saved.keyframes[2].pose);
  await page.reload();
  await open();
  await see(page, 'Pose 1 of 3');
  await tap(page, 'Pose 3');
  assert.equal(await hand.getAttribute('cy'), changed);
  await tap(page, 'Cancel');
  await visible(button(page, 'Adjust the figure'));
}
