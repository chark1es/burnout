import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { adb, attach, launch, pkg, readData, screenshot, shell, until } from './device.mjs';

const stop = () => shell('am', 'force-stop', pkg);
const index = () => readData('ota/index.json');

// Tauri resolves app_data_dir to Activity.dataDir. Stage while stopped using
// Index::install's on-disk representation, then let the real host verify it.
function stage(version) {
  const dir = `${process.env.RUNNER_TEMP}/device/${version}`;
  const active = JSON.parse(readFileSync(`${dir}/manifest.json`, 'utf8'));
  assert.equal(active.ui_version, version);
  assert.match(active.sha256, /^[0-9a-f]{64}$/);
  const previous = index().active;
  const write = (file, input) => adb(['shell', '-T', `run-as ${pkg} sh -c 'cat > ota/${file}'`], { input });
  write(`${active.sha256}.zip`, readFileSync(`${dir}/bundle.zip`));
  write('index.json', JSON.stringify({ active, previous, highest: version, attempts: 0 }));
  return active;
}

async function checkInterface(name) {
  await launch();
  const page = await attach();
  try {
    await page.tap(/^Settings$/);
    await page.see(/Interface 1\.0\.1\b/);
    await page.evaluate(() => [...document.querySelectorAll('p')]
      .find(p => p.textContent.includes('Interface 1.0.1')).scrollIntoView({ block: 'center' }));
    screenshot(name);
  } finally {
    page.close();
  }
}

export async function updates() {
  console.log('Confirming the signed WebView distribution');
  stop();
  const good = stage('1.0.1');
  await checkInterface('ota-confirmed');
  // ota_check can hold the same lock as ota_ready for its 45s network timeout.
  await until('ota_ready acknowledgement', () => index().attempts === null, 60000);
  assert.deepEqual(index().active, good);
  stop();

  const bad = stage('1.0.2');
  for (const attempts of [1, 2]) {
    console.log('Launching the unconfirmed bundle, attempt', attempts);
    await launch();
    const page = await attach();
    try {
      await page.see(/Unconfirmed 1\.0\.2/);
      assert.deepEqual(index(), { active: bad, previous: good, highest: '1.0.2', attempts });
      screenshot(`ota-pending-${attempts}`);
    } finally {
      page.close();
    }
    stop();
  }
  console.log('Checking rollback on the third launch');
  await checkInterface('ota-rollback');
  assert.deepEqual(index(), { active: good, previous: null, highest: '1.0.2', attempts: null });
}
