// A case of `case.cjs` inside Electron: `electron electron.cjs <process> <reporter> <library> <case>`, in its main
// process (`main`) or one it starts (`utility`), with its crash reporter not started (`none`), or started before the
// kernel's handler is in place (`before`) or after (`after`). Says what came of it and how many crashes were reported.
'use strict';
const { app, crashReporter, utilityProcess } = require('electron');
const { existsSync, mkdtempSync, readdirSync, rmSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { join } = require('node:path');
const { run } = require('./case.cjs');

const [inside, reporter, library, name] = process.argv.slice(-4);
const dumps = mkdtempSync(join(tmpdir(), 'hardwood-dumps-'));
app.setPath('crashDumps', dumps);
app.setPath('userData', join(dumps, 'user'));
app.dock?.hide();

const report = () => crashReporter.start({ uploadToServer: false });
if (reporter === 'before') report();

function reported() {
  if (!existsSync(dumps)) return 0;
  return readdirSync(dumps, { recursive: true }).filter((file) => String(file).endsWith('.dmp')).length;
}

async function utility(which) {
  const child = utilityProcess.fork(join(__dirname, 'case.cjs'), [library, which], {
    stdio: 'pipe',
    allowLoadingUnsignedLibraries: process.platform === 'darwin' ? true : undefined,
  });
  let said = '';
  child.stdout.on('data', (data) => (said += data));
  child.stderr.on('data', (data) => (said += data));
  // What it wrote last may come after its exit is told: each stream is read to its end too.
  const ended = (stream) => new Promise((resolve) => stream.once('end', resolve).once('close', resolve));
  const [code] = await Promise.all([
    new Promise((resolve) => child.once('exit', resolve)),
    ended(child.stdout),
    ended(child.stderr),
  ]);
  return `${said.trim()} (${code})`;
}

app.whenReady().then(async () => {
  try {
    if (reporter === 'after') {
      await run(library, 'copy');
      report();
    }
    const said = inside === 'main' ? await run(library, name) : await utility(name);
    await new Promise((resolve) => setTimeout(resolve, 500));
    console.log(`SAID ${said}`);
    console.log(`REPORTED ${reported()}`);
    rmSync(dumps, { recursive: true, force: true });
    app.exit(0);
  } catch (error) {
    console.error(error);
    app.exit(1);
  }
});
