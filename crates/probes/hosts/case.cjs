// What is run inside a host, a case at a time: in Node, in a thread of it, in Electron's own process and in one Electron
// starts (`electron.cjs`). `tests/hosts.rs` says what each is to answer.
'use strict';
const { mkdtempSync, rmSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { join } = require('node:path');
const { Worker, isMainThread, parentPort, workerData } = require('node:worker_threads');

const ROUNDS = 50;

// Reads a page past the end of its memory. A host that traps makes that a fault, and the fault an error.
const module_ = new WebAssembly.Module(
  // (memory 1) (func (export "read") (param i32) (result i32) local.get 0 i32.load)
  new Uint8Array([
    0, 97, 115, 109, 1, 0, 0, 0, 1, 6, 1, 96, 1, 127, 1, 127, 3, 2, 1, 0, 5, 3, 1, 0, 1, 7, 8, 1, 4, 114, 101, 97, 100,
    0, 0, 10, 9, 1, 7, 0, 32, 0, 40, 2, 0, 11,
  ]),
);
const wasm = new WebAssembly.Instance(module_).exports;

function trap() {
  if (wasm.read(0) !== 0) throw new Error('its memory is read');
  try {
    wasm.read(0x7fffffff);
  } catch (error) {
    if (error instanceof WebAssembly.RuntimeError) return;
    throw error;
  }
  throw new Error('a read past its memory did not trap');
}

function inADirectory(run) {
  const dir = mkdtempSync(join(tmpdir(), 'hardwood-host-'));
  try {
    return run(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function faultInTheCopy(addon) {
  const said = inADirectory((dir) => addon.faultInTheCopy(dir));
  if (said !== 'past the end') throw new Error(said);
}

// A thread of the host that alone loads the library, or one of several.
function inAThread(library, name) {
  return new Promise((resolve, reject) => {
    const worker = new Worker(__filename, { workerData: { library, name } });
    worker.once('error', reject);
    worker.once('exit', (code) => (code === 0 ? resolve() : reject(new Error(`the thread ended with ${code}`))));
  });
}

const cases = {
  // A fault in the copy is an error, again and again, and the host goes on.
  copy(library) {
    const addon = require(library);
    for (let n = 0; n < ROUNDS; n++) faultInTheCopy(addon);
  },
  // With the handler in place, what the host makes of a fault of its own is as it was, between faults of the copy. The
  // copy's is first, since the handler is put in place by it, and a host that ends by its own has no second.
  trap(library) {
    const addon = require(library);
    for (let n = 0; n < ROUNDS; n++) {
      faultInTheCopy(addon);
      trap();
    }
  },
  // What the host makes of a fault of its own with no library loaded: what the case above is held to.
  trapWithout() {
    for (let n = 0; n <= ROUNDS; n++) trap();
  },
  // The same in several threads of the host at once, which share the handler.
  async threads(library) {
    await Promise.all(Array.from({ length: 4 }, () => inAThread(library, 'trap')));
    trap();
  },
  // The library loaded by a thread alone, which ends: the host lets go of it, and then has a fault of its own.
  async unloaded(library) {
    for (let n = 0; n < 5; n++) {
      await inAThread(library, 'copy');
      trap();
    }
    cases.trap(library);
  },
  // A fault that is nobody's, with the handler in place and without it: the host ends the same way.
  elsewhere(library) {
    const addon = require(library);
    faultInTheCopy(addon);
    addon.faultElsewhere('');
  },
  elsewhereWithout(library) {
    require(library).faultElsewhere('');
  },
  // That the host's traps are faults at all, which the cases above mean nothing without: with both signals the system's
  // again, one ends the process.
  trapIsAFault(library) {
    trap();
    require(library).faultsToTheSystem('');
    trap();
  },
};

async function run(library, name) {
  await cases[name](library);
  return 'as it should';
}

module.exports = { run };

if (!isMainThread && workerData && workerData.library) {
  run(workerData.library, workerData.name);
} else if (require.main === module || process.parentPort) {
  const [library, name] = process.argv.slice(-2);
  run(library, name).then(
    (said) => {
      console.log(said);
      process.exit(0);
    },
    (error) => {
      console.error(error);
      process.exit(1);
    },
  );
}
