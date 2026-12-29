import { execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { writeFileSync } from 'node:fs';
import { setTimeout as delay } from 'node:timers/promises';

export const pkg = 'dev.spwnd.burnout';
export const out = 'artifacts/android';

export function adb(args, options = {}) {
  return execFileSync('adb', args, {
    encoding: 'utf8', timeout: 15000, maxBuffer: 32 * 1024 * 1024, ...options,
  });
}

export const shell = (...args) => adb(['shell', ...args.map(String)]).trim();
export const pid = () => shell('pidof', pkg);

// System UI and the launcher can stall on the first cold boot. Only press
// Wait for those processes, and never obscure an ANR in Burnout itself.
let waitedForSystem = false;
export function focus() {
  const window = shell('dumpsys window | grep mCurrentFocus');
  if (!/Application Not Responding|isn.t responding/i.test(window)) return window;
  if (!waitedForSystem && /com\.android\.(systemui|launcher3)|nexuslauncher/i.test(window)) {
    const wait = nativeFind(/:id\/aerr_wait$|^Wait$/);
    if (wait) {
      screenshot('system-anr');
      console.warn(`::warning::Waiting for ${window}`);
      waitedForSystem = true;
      input('tap', wait.x, wait.y);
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
        text: attr('text'), description: attr('content-desc'), id: attr('resource-id'),
        x: Math.round((l + r) / 2), y: Math.round((t + b) / 2),
      });
    }
  }
  return nodes;
}

export function nativeFind(pattern) {
  return nativeNodes().find(n => pattern.test(n.text) || pattern.test(n.description) || pattern.test(n.id));
}

export async function nativeTap(pattern) {
  const { x, y } = await until(String(pattern), () => focus() && nativeFind(pattern));
  input('tap', x, y);
}

// A WebView exposes individual page sockets. Evaluate read-only probes and
// scroll targets into view here, but deliver every gesture via Android input.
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

  const text = () => evaluate(() => document.body?.innerText.replace(/\s+/g, ' ') || '');
  const see = pattern => until(String(pattern), async () => pattern.test(await text()));
  async function tap(pattern) {
    await until('WebView input focus', inApp);
    const [x, y] = await until(`tappable ${pattern}`, () => evaluate(async source => {
      const match = new RegExp(source, 'i');
      const button = [...document.querySelectorAll('button')].find(b =>
        !b.disabled && b.getClientRects().length &&
        match.test(b.getAttribute('aria-label') || b.innerText.trim()));
      if (!button) return;
      await document.fonts.ready;
      button.scrollIntoView({ block: 'center', behavior: 'instant' });
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
      const rect = button.getBoundingClientRect();
      const x = rect.x + rect.width / 2;
      const y = rect.y + rect.height / 2;
      if (button.contains(document.elementFromPoint(x, y))) {
        return [Math.round(x * devicePixelRatio), Math.round(y * devicePixelRatio)];
      }
    }, pattern.source));
    input('tap', x, y);
  }

  function close() {
    ws.close();
    adb(['forward', '--remove', `tcp:${port}`]);
  }
  return { evaluate, text, see, tap, close };
}
