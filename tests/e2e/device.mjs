import { execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { writeFileSync } from 'node:fs';
import { setTimeout as delay } from 'node:timers/promises';
import { ui } from './selectors.mjs';

export const pkg = 'dev.spwnd.burnout';
export const out = 'artifacts/android';

export function adb(args, options = {}) {
  return execFileSync('adb', args, {
    encoding: 'utf8', timeout: 15000, maxBuffer: 32 * 1024 * 1024, ...options,
  });
}

export const shell = (...args) => adb(['shell', ...args.map(String)]).trim();
export const pid = () => shell('pidof', pkg);

// System UI and the launcher can stall on the first cold boot. Only answer for
// those processes, and never obscure an ANR in Burnout itself. A launcher that
// stays stuck asks again five seconds after every Wait. Android starts a fresh
// one once it is closed.
let waitedForSystem = false;
export function focus() {
  const window = shell('dumpsys window | grep mCurrentFocus');
  if (!/Application Not Responding|isn.t responding/i.test(window)) return window;
  const launcher = /launcher3|nexuslauncher/i.test(window);
  if (launcher || (!waitedForSystem && /com\.android\.systemui/i.test(window))) {
    const answer = nativeFind(waitedForSystem ? /:id\/aerr_close$|^Close app$/ : /:id\/aerr_wait$|^Wait$/);
    if (answer) {
      screenshot('system-anr');
      console.warn(`::warning::${waitedForSystem ? 'Closing' : 'Waiting for'} ${window}`);
      waitedForSystem = true;
      input('tap', answer.x, answer.y);
    }
  }
  return '';
}
export const inApp = () => focus().includes(`${pkg}/`);
export const input = (...args) => shell('input', ...args);
export const readData = path => JSON.parse(shell('run-as', pkg, 'cat', path));

export async function until(label, probe, timeout = 25000) {
  const deadline = performance.now() + timeout;
  let lastError;
  do {
    try {
      const value = await probe();
      if (value) return value;
    } catch (error) {
      lastError = error;
    }
    await delay(200);
  } while (performance.now() < deadline);
  throw new Error(`Timed out waiting for ${label}`, { cause: lastError });
}

export function screenshot(name) {
  const bytes = adb(['exec-out', 'screencap', '-p'], { encoding: 'buffer' });
  writeFileSync(`${out}/${name}.png`, bytes);
  return bytes;
}

export async function launch() {
  // Avoid blocking on am -W while a system dialog has focus.
  shell('am', 'start', '-n', `${pkg}/.MainActivity`);
  await until('Burnout in foreground', inApp, 30000);
  return pid();
}

let nextBack = 0;
export async function back() {
  // MainActivity consumes repeat presses inside its 400 ms navigation deadline.
  await until('Back enabled', () => performance.now() >= nextBack);
  input('keyevent', 'BACK');
  nextBack = performance.now() + 400;
}

// UIAutomator is also available in the release APK, where CDP is disabled.
export function nativeNodes() {
  // A dump can fail to acquire a root during transitions. Never reuse an
  // earlier window's bounds, especially after a permission prompt.
  const xml = shell('rm -f /sdcard/burnout.xml && uiautomator dump /sdcard/burnout.xml >/dev/null && cat /sdcard/burnout.xml');
  writeFileSync(`${out}/last-window.xml`, xml);
  const nodes = [];
  for (const [node] of xml.matchAll(/<node\b[^>]+>/g)) {
    const attr = key => node.match(new RegExp(` ${key}="([^"]*)"`))?.[1] || '';
    const [l, t, r, b] = attr('bounds').match(/\d+/g)?.map(Number) || [];
    if (r > l && b > t) {
      nodes.push({
        package: attr('package'), text: attr('text'), description: attr('content-desc'), id: attr('resource-id'),
        clickable: attr('clickable') === 'true' && attr('enabled') === 'true',
        x: Math.round((l + r) / 2), y: Math.round((t + b) / 2),
      });
    }
  }
  return nodes;
}

export function nativeFind(pattern) {
  // WebView also exposes a full-screen, non-clickable node whose text
  // concatenates its descendants. Its centre can be far from the control.
  return nativeNodes().find(n => n.clickable &&
    (pattern.test(n.text) || pattern.test(n.description) || pattern.test(n.id)));
}

export async function nativeTap(pattern) {
  const { x, y } = await until(String(pattern), () => focus() && nativeFind(pattern));
  input('tap', x, y);
}

// Runs in the WebView. Observe delivery before Leptos handles the event and
// potentially removes the button or opens a native activity.
async function prepareTap({ source, selector, layer }) {
  const match = new RegExp(source, 'i');
  const top = document.querySelector(layer);
  if (!top) return;
  const button = [...top.querySelectorAll(selector)].find(b =>
    !b.disabled && b.getClientRects().length &&
    match.test(b.getAttribute('aria-label') || b.innerText.trim()));
  if (!button) return;
  await document.fonts.ready;
  button.scrollIntoView({ block: 'center', behavior: 'instant' });
  const rect = button.getBoundingClientRect();
  for (let frame = 0; frame < 3; frame++) {
    await new Promise(requestAnimationFrame);
    const next = button.getBoundingClientRect();
    if (['x', 'y', 'width', 'height'].some(key => rect[key] !== next[key])) return;
  }
  const x = Math.round((rect.x + rect.width / 2) * devicePixelRatio);
  const y = Math.round((rect.y + rect.height / 2) * devicePixelRatio);
  const hit = document.elementFromPoint(x / devicePixelRatio, y / devicePixelRatio);
  if (button.disabled || !button.contains(hit)) return;

  const controller = new AbortController();
  const options = { capture: true, passive: true, signal: controller.signal };
  const receipt = { result: null, started: false, controller };
  window.__burnoutTap = receipt;
  function record(result) {
    receipt.result = result;
    controller.abort();
  }
  window.addEventListener('pointerdown', event => {
    if (event.isTrusted) receipt.started = true;
  }, options);
  // Tapping an expanding field can move it under the finger as it focuses. A
  // slow device can stretch the tap into a long press. That takes the focus
  // before the finger lifts and opens no keyboard on an empty field.
  if (button.matches('input, textarea')) {
    let held = false, lifted = false;
    button.addEventListener('focus', () => {
      if (!receipt.started) return;
      if (lifted) record('hit'); else held = true;
    }, options);
    window.addEventListener('pointerup', event => {
      if (!event.isTrusted) return;
      lifted = true;
      if (held) record('miss');
    }, options);
  }
  window.addEventListener('click', event => {
    if (!event.isTrusted) return;
    if (event.composedPath().includes(button)) record('hit');
    else if (event.target.closest('button, a, input, select, textarea, label, summary, [role=button]')) {
      record('unexpected control');
    } else record('miss');
  }, options);
  window.addEventListener('pointercancel', event => {
    if (event.isTrusted) record('miss');
  }, options);
  return [x, y];
}

// CDP is for observation and scrolling. Deliver every gesture via Android input.
export async function attach() {
  const port = adb(['forward', 'tcp:0', `localabstract:webview_devtools_remote_${pid()}`]).trim();
  const target = await until('Burnout WebView', async () => {
    const res = await fetch(`http://127.0.0.1:${port}/json`, { signal: AbortSignal.timeout(2000) });
    return (await res.json()).find(t => t.type === 'page' && t.url.startsWith('https://tauri.localhost'));
  }, 30000);
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await once(ws, 'open', { signal: AbortSignal.timeout(10000) });
  let id = 0;

  // The flow issues one command at a time, with no subscribed event domains.
  async function evaluate(fn, arg) {
    const expression = `(${fn})(${JSON.stringify(arg)})`;
    const signal = AbortSignal.timeout(10000);
    ws.send(JSON.stringify({
      id: ++id, method: 'Runtime.evaluate', params: { expression, returnByValue: true, awaitPromise: true },
    }));
    for (;;) {
      const [event] = await once(ws, 'message', { signal });
      const reply = JSON.parse(event.data);
      if (reply.id !== id) continue;
      if (reply.error) throw new Error(reply.error.message);
      if (reply.result.exceptionDetails) throw new Error(reply.result.result.description);
      return reply.result.result.value;
    }
  }

  const text = () => evaluate(layer =>
    (document.querySelector(layer) || document.body)?.innerText.replace(/\s+/g, ' ') || '', ui.layer);
  const see = pattern => until(String(pattern), async () => pattern.test(await text()));
  async function tap(pattern, selector = 'button') {
    for (let attempt = 1; attempt <= 3; attempt++) {
      await until('WebView input focus', inApp);
      const [x, y] = await until(`stable ${pattern}`, () => evaluate(prepareTap, { source: pattern.source, selector, layer: ui.layer }));
      input('tap', x, y);
      // Give a dropped tap time to reach the WebView. Once a gesture starts,
      // require an explicit result. Never replay on a CDP or app timeout.
      const sent = performance.now();
      const result = await until(`click on ${pattern}`, () => evaluate(elapsed => {
        const receipt = window.__burnoutTap;
        if (receipt.result) return receipt.result;
        if (!receipt.started && elapsed >= 3000) {
          receipt.controller.abort();
          return 'miss';
        }
      }, performance.now() - sent));
      if (result === 'hit') return;
      if (result !== 'miss') throw new Error(`Tap on ${pattern} reached ${result}`);
      console.warn(`Missed ${pattern} at (${x}, ${y}) on attempt ${attempt}`);
    }
    throw new Error(`Failed to tap ${pattern} after 3 attempts`);
  }

  function close() {
    ws.close();
    adb(['forward', '--remove', `tcp:${port}`]);
  }
  return { evaluate, text, see, tap, close };
}
