import assert from 'node:assert/strict';
import test from 'node:test';
import { classify, incidents, relevant } from './anr.mjs';

// Android 35 threadtime format. Memory PSI deliberately exceeds the cutoff.
const file = 'anr_2026-12-29-10-50-36-137';
const log = [
  'I am_anr  : [0,6011,dev.spwnd.burnout,545832518,Input dispatching timed out]',
  'I ActivityManager: Dumping to /data/anr/' + file,
  'E ActivityManager: ANR in dev.spwnd.burnout (dev.spwnd.burnout/.MainActivity)',
  'E ActivityManager: PID: 6011',
  'E ActivityManager: ----- Output from /proc/pressure/memory -----',
  'E ActivityManager: some avg10=99.00 avg60=88.06',
  'E ActivityManager: ----- End output from /proc/pressure/memory -----',
  'E ActivityManager: ----- Output from /proc/pressure/cpu -----',
  'E ActivityManager: some avg10=80.00 avg60=88.06',
  'E ActivityManager: full avg10=0.00 avg60=0.00',
  'E ActivityManager: ----- End output from /proc/pressure/cpu -----',
].map(row => '12-29 10:50:39.748   587  6319 ' + row).join('\n');
const trace = `----- pid 6011 at 2026-12-29 10:50:36 -----
Cmd line: dev.spwnd.burnout
"main" prio=5 tid=1 Native
  | sysTid=6011 nice=-10
  | state=S schedstat=( 0 0 0 )
  native: #00 pc 001 libc.so (__epoll_pwait+10)
  native: #01 pc 002 libutils.so (android::Looper::pollInner+184)
  at android.os.MessageQueue.nativePollOnce(Native Method)
  at android.os.MessageQueue.next(MessageQueue.java:346)
  at android.os.Looper.loopOnce(Looper.java:189)

"worker" prio=5 tid=3 Runnable
  at dev.spwnd.burnout.Worker.run(Worker.kt:1)

----- end 6011 -----`;
const render = trace.replace('__epoll_pwait', 'pthread_cond_wait')
  .replace('android::Looper::pollInner', 'android::uirenderer::renderthread::DrawFrameTask::postAndWait')
  .replace('os.MessageQueue.nativePollOnce', 'graphics.HardwareRenderer.nSyncAndDrawFrame')
  .replace('os.MessageQueue.next', 'graphics.HardwareRenderer.syncAndDrawFrame');

function check(report, dump) {
  return classify(incidents(report), new Map([[file, dump]]));
}

test('overlapping logcat sources preserve the number of ANRs and the complete report', () => {
  assert.deepEqual(incidents(log.split('\n')[0], log), incidents(log));
  assert.equal(incidents(log + '\n' + log, log).length, 2);
  assert.equal(incidents(log, log + '\n' + log).length, 2);
  assert.equal(incidents(log, log.replaceAll('39.748', '49.748')).length, 2);
});

test('only Burnout and unidentified stalls count', () => {
  const google = log.replaceAll('dev.spwnd.burnout', 'com.google.android.gms.persistent').replaceAll('6011', '1314');
  const later = google.replaceAll('39.748', '49.748');
  assert.equal(incidents(google + '\n' + later).length, 2);
  assert.deepEqual(relevant(incidents(google + '\n' + later)), []);
  assert.equal(relevant(incidents(google + '\n' + log)).length, 1);
  assert.equal(relevant(incidents(log + '\n' + log)).length, 2);
  assert.equal(relevant(incidents('12-29 10:50:39.748 I am_anr  : truncated')).length, 1);
});

test('warning requires a saturated CPU and a sleeping main thread with known frames', () => {
  assert.match(check(log, trace), /idle message queue[\s\S]*__epoll_pwait/);
  assert.match(check(log, render), /waiting for RenderThread[\s\S]*pthread_cond_wait/);
});

test('missing, ambiguous, mismatched or low-pressure evidence fails', () => {
  for (const report of [
    log + '\n' + log, log.replace('80.00', '79.99'), log.replaceAll('/cpu', '/io'),
    log.replace('PID: 6011', 'PID: 6012'), log.replace('6319 I am_anr', '6320 I am_anr'),
    log.replace(file, file + '-1'),
  ]) assert.throws(() => check(report, trace));
  for (const dump of [undefined, trace.replace('end 6011', 'end 6012'), trace.replace('sysTid=6011', 'sysTid=6012')]) {
    assert.throws(() => check(log, dump));
  }
});

test('app frames, locks, Binder, runnable threads and unknown waits fail despite saturation', () => {
  for (const frame of ['at dev.spwnd.burnout.MainActivity.onCreate()', 'native: #03 libburnout.so',
    '- waiting to lock <0x001>', 'at android.os.BinderProxy.transactNative(Native Method)']) {
    assert.throws(() => check(log, render.replace('  at android.os.Looper', '  ' + frame + '\n  at android.os.Looper')));
  }
  assert.throws(() => check(log, trace.replace('state=S', 'state=R')));
  assert.throws(() => check(log, trace.replace('__epoll_pwait', 'read')));
  assert.throws(() => check(log, render.replace('DrawFrameTask::postAndWait', 'unknown')));
});
