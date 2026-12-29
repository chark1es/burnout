import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { setTimeout as delay } from 'node:timers/promises';
import { adb, out } from './device.mjs';
import { classify, incidents, relevant } from './anr.mjs';

const redact = text => text.replace(/(?<![\w-])[\w-]{43}(?![\w-])/g, '[redacted]');
const dir = out + '/anr';

function pullTraces() {
  adb(['root'], { timeout: 10000 });
  adb(['wait-for-device'], { timeout: 15000 });
  const temp = mkdtempSync(process.env.RUNNER_TEMP + '/burnout-traces-');
  const traces = new Map();
  try {
    adb(['pull', '/data/anr', temp + '/anr'], { timeout: 25000 });
    for (const entry of readdirSync(temp + '/anr', { withFileTypes: true })) {
      if (!entry.isFile()) continue;
      const data = readFileSync(temp + '/anr/' + entry.name, 'utf8');
      writeFileSync(dir + '/' + entry.name, redact(data));
      traces.set(entry.name, data);
    }
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
  return traces;
}

async function checkAnrs() {
  // Keep the live stream for early events that rotated out of logcat. Merge
  // a final dump to include any records still buffered on the adb connection.
  const dump = adb(['logcat', '-b', 'events', '-b', 'system', '-b', 'main', '-d',
    '-v', 'threadtime', 'am_anr:I', 'ActivityManager:I', '*:S']);
  const stream = () => readFileSync(process.env.RUNNER_TEMP + '/anr.log', 'utf8');
  const all = incidents(stream(), dump);
  let events = relevant(all);
  for (const other of all.filter(e => !events.includes(e))) console.log('Ignoring a stall in another app:', other.name);
  if (!events.length) return;
  mkdirSync(dir, { recursive: true });
  // The event precedes the completed report by several seconds.
  for (let i = 0; i < 20; i++) {
    if (events.every(e => e.report.at(-1)?.includes('End output from /proc/pressure/cpu'))) break;
    await delay(500);
    events = relevant(incidents(stream(), dump));
  }
  writeFileSync(dir + '/activity-manager.txt', redact(events.map(e => [e.line, ...e.report].join('\n')).join('\n\n')));
  const traces = pullTraces();
  const warning = classify(events, traces);
  console.warn('::warning::' + redact(warning).replaceAll('%', '%25').replaceAll('\n', '%0A'));
}

// Capture ANR evidence even if a separate crash occurred. Neither an ANR
// warning nor a successful functional check can excuse a nonempty crash buffer.
const crash = adb(['logcat', '-b', 'crash', '-d']);
try {
  await checkAnrs();
} finally {
  assert.equal(crash.replace(/^-+ beginning of crash$/gm, '').trim(), '', crash);
}
