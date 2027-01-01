import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { ui } from './selectors.mjs';
import { adb, attach, launch, pkg, readData, screenshot, shell, until } from './device.mjs';

const stop = () => shell('am', 'force-stop', pkg);
const index = () => readData('ota/index.json');

// Tauri resolves app_data_dir to Activity.dataDir. Stage while stopped using
// Index::install's on-disk representation, then let the real host verify it.
function stage(version, { api, schema }, previous = null) {
  const dir = `${process.env.RUNNER_TEMP}/device/${version}`;
  const active = JSON.parse(readFileSync(`${dir}/manifest.json`, 'utf8'));
  assert.equal(active.ui_version, version);
  assert.equal(active.schema_version, schema);
  assert.equal(active.min_host_api, api);
  assert.match(active.sha256, /^[0-9a-f]{64}$/);
  const write = (file, input) => adb(['shell', '-T', `run-as ${pkg} sh -c 'cat > ota/${file}'`], { input });
  write(`${active.sha256}.zip`, readFileSync(`${dir}/bundle.zip`));
  write('index.json', JSON.stringify({ active, previous, highest: version, attempts: 0 }));
  return active;
}

async function checkInterface(name, version) {
  await launch();
  const page = await attach();
  try {
    await page.see(/Continue without an account|Pick another move/);
    if ((await page.text()).includes('Continue without')) {
      await page.tap(/^Continue without/);
      await page.tap(/^Skip for now$/);
    }
    await page.tap(/^You$/);
    await page.tap(/^Updates and about/);
    await until('Interface ' + version, () => page.evaluate(({ selector, version }) => {
      const row = [...document.querySelectorAll(selector)].find(p => p.textContent.endsWith('Interface ' + version));
      row?.scrollIntoView({ block: 'center' });
      return !!row;
    }, { selector: ui.version, version }));
    screenshot(name);
  } finally {
    page.close();
  }
}

export async function updates() {
  console.log('Confirming the signed WebView distribution');
  // A migration or account failure must not poison the rollback scenario.
  assert.equal(shell('pm', 'clear', pkg), 'Success');
  shell('run-as', pkg, 'mkdir', '-p', 'ota');
  const fixtures = JSON.parse(readFileSync(`${process.env.RUNNER_TEMP}/device/ota.json`, 'utf8'));
  const good = stage(fixtures.good, fixtures);
  await checkInterface('ota-confirmed', fixtures.good);
  // ota_check briefly shares the index lock with ota_ready during filesystem commits.
  await until('ota_ready acknowledgement', () => index().attempts === null, 60000);
  assert.deepEqual(index().active, good);
  stop();

  const bad = stage(fixtures.bad, fixtures, good);
  for (const attempts of [1, 2]) {
    console.log('Launching the unconfirmed bundle, attempt', attempts);
    await launch();
    const page = await attach();
    try {
      await until('Unconfirmed interface', async () => (await page.text()).trim() === 'Unconfirmed ' + fixtures.bad);
      assert.deepEqual(index(), { active: bad, previous: good, highest: fixtures.bad, attempts });
      screenshot(`ota-pending-${attempts}`);
    } finally {
      page.close();
    }
    stop();
  }
  console.log('Checking rollback on the third launch');
  await checkInterface('ota-rollback', fixtures.good);
  assert.deepEqual(index(), { active: good, previous: null, highest: fixtures.bad, attempts: null });
}
