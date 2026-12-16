// End-to-end test of the built app through tauri-driver (WebKitWebDriver on Linux), following the
// Tauri WebdriverIO guide. Run from apps/desktop, after building (see README.md):
//   xvfb-run -a npx wdio run e2e/wdio.conf.ts
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, mkdirSync } from "node:fs";
import { tmpdir, homedir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

import { bin } from "./paths";

const here = path.dirname(fileURLToPath(import.meta.url));

let tauriDriver: ChildProcess | undefined;
let testMic: ChildProcess | undefined;
let exiting = false;

/** Start the virtual mic and wait for the ALSA config path it prints. */
function startMic(): Promise<string> {
  return new Promise((resolve, reject) => {
    testMic = spawn(bin("rs-test-mic"), [], { stdio: ["pipe", "pipe", "inherit"] });
    testMic.on("error", reject);
    testMic.on("exit", (c) => reject(new Error(`rs-test-mic exited (${c})`)));
    createInterface({ input: testMic.stdout! }).once("line", resolve);
  });
}

function cleanup() {
  exiting = true;
  tauriDriver?.kill();
  testMic?.stdin?.end();
  testMic?.kill();
}

export const config: WebdriverIO.Config = {
  host: "127.0.0.1",
  port: 4444,
  specs: [path.join(here, "specs", "**", "*.spec.ts")],
  maxInstances: 1,
  capabilities: [
    {
      maxInstances: 1,
      // @ts-expect-error tauri-driver's own capability
      "tauri:options": { application: bin("reactionstudio-app") },
    },
  ],
  reporters: ["spec"],
  framework: "mocha",
  mochaOpts: { ui: "bdd", timeout: 300_000 },
  logLevel: "warn",

  onPrepare: async () => {
    for (const b of ["reactionstudio-app", "reactionstudio", "rs-fixture", "rs-test-mic", "rs-sync-check"]) {
      if (!existsSync(bin(b))) throw new Error(`${bin(b)} is missing: build first (see e2e/README.md)`);
    }
    // found in the real home; the worker inherits it (and the temporary HOME set below)
    process.env.TAURI_DRIVER ??= path.join(homedir(), ".cargo", "bin", "tauri-driver");
    // a fresh home, config, data and cache, so the run touches nothing of the user's
    const tmp = mkdtempSync(path.join(tmpdir(), "rs-e2e-"));
    for (const d of ["home", "config", "data", "cache"]) mkdirSync(path.join(tmp, d));
    process.env.RS_E2E_TMP = tmp;
    process.env.HOME = path.join(tmp, "home");
    process.env.XDG_CONFIG_HOME = path.join(tmp, "config");
    process.env.XDG_DATA_HOME = path.join(tmp, "data");
    process.env.XDG_CACHE_HOME = path.join(tmp, "cache");
    process.env.RS_TEST_DEVICES = "1";
    const fx = spawnSync(bin("rs-fixture"), [path.join(tmp, "source.mp4"), "20"], { stdio: "inherit" });
    if (fx.status !== 0) throw new Error("rs-fixture failed");
    process.env.ALSA_CONFIG_PATH = await startMic();
  },

  beforeSession: () => {
    tauriDriver = spawn(process.env.TAURI_DRIVER!, [], { stdio: [null, process.stdout, process.stderr] });
    tauriDriver.on("error", (e) => {
      console.error("tauri-driver error:", e);
      process.exit(1);
    });
    tauriDriver.on("exit", (code) => {
      if (!exiting) {
        console.error("tauri-driver exited with code:", code);
        process.exit(1);
      }
    });
  },

  afterSession: cleanup,
  onComplete: cleanup,
};

for (const sig of ["exit", "SIGINT", "SIGTERM", "SIGHUP"] as const) process.on(sig, cleanup);
