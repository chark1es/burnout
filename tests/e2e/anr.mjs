// Android 35 emits an am_anr event, then writes the dump path and pressure
// report on the same system_server thread. Never borrow another ANR's PSI,
// even from another occurrence in the same process.
import assert from 'node:assert/strict';
import { pkg } from './device.mjs';

function parseLog(log) {
  const events = [];
  const current = new Map();
  for (const line of log.split('\n')) {
    const match = line.match(/\s(\d+)\s+(\d+)\s+[A-Z]\s+(am_anr|ActivityManager)\s*:\s*(.*)$/);
    if (!match) {
      if (/am_anr\s*:/.test(line)) events.push({ line, report: [] });
      continue;
    }
    const [, server, tid, tag, text] = match;
    const key = server + ':' + tid;
    if (tag === 'am_anr') {
      const [, pid, name] = text.match(/^\[\d+,(\d+),([^,]+),/) || [];
      const event = { pid, name, line, report: [] };
      current.set(key, event);
      events.push(event);
    } else if (current.has(key)) {
      const event = current.get(key);
      event.report.push(text);
      if (text.includes('End output from /proc/pressure/cpu')) current.delete(key);
    }
  }
  return events;
}

// The live log survives buffer rotation. The final dump can include events
// still in transit. Match each timestamped event at most once across logs.
export function incidents(stream, dump = '') {
  const remaining = parseLog(dump);
  const events = parseLog(stream).map(event => {
    const i = remaining.findIndex(other => other.line === event.line);
    if (i === -1) return event;
    const [other] = remaining.splice(i, 1);
    return event.report.length >= other.report.length ? event : other;
  });
  return events.concat(remaining);
}

export function isBurnout(event) {
  return event.name === pkg || event.name?.startsWith(pkg + ':') ||
    event.name?.startsWith(pkg + '.') || (!event.name && event.line.includes(pkg));
}

// Google apps often stall while a two-core emulator boots. Those say nothing
// about Burnout. An event that names no process is kept, since it could be ours.
export const relevant = events => events.filter(event => isBurnout(event) || !event.name);

function evidence(event) {
  const { name, pid, report } = event;
  const headers = report.filter(line => line.startsWith('ANR in '));
  assert.ok(headers.length === 1 && headers[0].split(/\s+/)[2] === name && report.includes('PID: ' + pid),
    'Missing or mismatched ActivityManager ANR report');
  const dumps = report.filter(line => line.startsWith('Dumping to '));
  const file = dumps[0]?.match(/^Dumping to \/data\/anr\/(anr_[\d-]+)$/)?.[1];
  assert.ok(file && dumps.length === 1, 'Missing or ambiguous ANR dump path');
  const start = report.indexOf('----- Output from /proc/pressure/cpu -----');
  const end = report.indexOf('----- End output from /proc/pressure/cpu -----');
  assert.ok(start > report.indexOf(headers[0]) && end > start, 'Missing CPU pressure report');
  const sample = report.slice(start + 1, end).filter(line => line.startsWith('some '));
  const pressure = Number(sample[0]?.match(/^some avg10=(\d+(?:\.\d+)?)\s/)?.[1]);
  assert.ok(sample.length === 1 && pressure >= 80 && pressure <= 100,
    'ANR without CPU saturation (CPU some avg10=' + pressure + '%)');
  return { file, pressure };
}

function mainThread(trace, event) {
  const processes = trace.split(/^----- pid /m).slice(1);
  const block = processes.find(p => p.startsWith(event.pid + ' at '));
  assert.ok(block && block.includes('\n----- end ' + event.pid + ' -----'), 'Incomplete process dump');
  assert.equal(block.match(/^Cmd line: (.+)$/m)?.[1], event.name, 'ANR trace process mismatch');
  const main = block.match(/^"main" [^\n]*\btid=1\b[^\n]*\n(?:[ \t]+[^\n]*\n)+/m)?.[0];
  assert.ok(main && main.includes('sysTid=' + event.pid + ' '), 'Missing matching Android main thread');
  return main;
}

export function classify(events, traces) {
  assert.equal(events.length, 1, 'Expected exactly one ANR during device checks');
  const [event] = events;
  assert.ok(isBurnout(event) && event.pid, 'Unidentified Burnout ANR');
  const { file, pressure } = evidence(event);
  const trace = traces.get(file);
  assert.ok(trace, 'Missing ANR trace ' + file);
  const main = mainThread(trace, event);
  const frames = main.split('\n').map(line => line.trim()).filter(line => /^(native:|at )/.test(line));
  const java = frames.find(frame => frame.startsWith('at ')) || '';
  const top = [...new Set([...frames.slice(0, 5), java])].join('\n');
  const reject = reason => { throw new Error(reason + '\n' + top); };

  // Require positive evidence of a sleeping system wait. A callback may be
  // running inside nativePollOnce, so finding it lower in the stack is unsafe.
  if (/dev[./]spwnd[./]|libburnout/i.test(main)) reject('Burnout code on the main thread');
  if (/BinderProxy|IPCThreadState|libbinder|transactNative|waiting to lock|held by thread|monitor contention|pthread_mutex_lock|LockSupport\.park/i.test(main)) {
    reject('Main thread blocked in Binder or on a lock');
  }
  if (!/^"main" .*\bNative$/m.test(main) || !/\| state=S\b/.test(main)) reject('Main thread is not asleep in native code');
  const native = frames.filter(frame => frame.startsWith('native:'));
  const wait = native.slice(0, 3).join('\n');
  const idle = /^at android\.os\.MessageQueue\.nativePollOnce\(/.test(java) &&
    /android\.os\.MessageQueue\.next\(/.test(main) && /android\.os\.Looper\.loop/.test(main) &&
    /epoll_p?wait/.test(wait) && native.some(frame => /android::Looper::poll/.test(frame));
  const render = /^at android\.(graphics\.HardwareRenderer|view\.ThreadedRenderer)\.nSyncAndDrawFrame\(/.test(java) &&
    native.some(frame => /DrawFrameTask::postAndWait|RenderProxy::syncAndDrawFrame/.test(frame)) &&
    /futex_wait|pthread_cond_(?:timed)?wait|condition_variable::wait/.test(wait);
  if (!idle && !render) reject('Unexplained ANR main-thread stack');
  return 'One Burnout ANR, CPU some avg10=' + pressure + '%, ' +
    (idle ? 'idle message queue' : 'waiting for RenderThread') + ' (' + file + ')\n' + top;
}
