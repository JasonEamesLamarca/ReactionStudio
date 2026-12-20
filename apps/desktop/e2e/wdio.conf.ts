// End-to-end test of the built app through tauri-driver (WebKitWebDriver on Linux, Microsoft Edge
// WebDriver on Windows), following the Tauri WebdriverIO guide. Run from apps/desktop, after
// building (see README.md):
//   Linux:   xvfb-run -a npx wdio run e2e/wdio.conf.ts
//   Windows: npx wdio run e2e/wdio.conf.ts   (in a desktop session; MSEDGEDRIVER = msedgedriver.exe)
import { execFileSync, spawn, spawnSync, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, mkdirSync, rmSync } from "node:fs";
import { tmpdir, homedir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

import { bin } from "./paths";

const here = path.dirname(fileURLToPath(import.meta.url));
const win = process.platform === "win32";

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
  // Windows: the app keeps projects in the user's Videos folder; remove only this run's project
  if (win && process.env.RS_E2E_PROJECTS && process.env.RS_E2E_PROJECT && !process.env.RS_E2E_KEEP) {
    rmSync(path.join(process.env.RS_E2E_PROJECTS, process.env.RS_E2E_PROJECT), { recursive: true, force: true });
  }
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
    const tools = ["reactionstudio-app", "reactionstudio", "rs-fixture", "rs-sync-check"];
    tools.push(win ? "rs-screen-contrast" : "rs-test-mic");
    for (const b of tools) {
      if (!existsSync(bin(b))) throw new Error(`${bin(b)} is missing: build first (see e2e/README.md)`);
    }
    if (win && !(process.env.MSEDGEDRIVER && existsSync(process.env.MSEDGEDRIVER))) {
      throw new Error("set MSEDGEDRIVER to msedgedriver.exe matching the WebView2 version (see e2e/README.md)");
    }
    // found in the real home; the worker inherits it (and the temporary HOME set below)
    process.env.TAURI_DRIVER ??= path.join(homedir(), ".cargo", "bin", win ? "tauri-driver.exe" : "tauri-driver");
    // a fresh home, config, data and cache, so the run touches nothing of the user's
    const tmp = mkdtempSync(path.join(tmpdir(), "rs-e2e-"));
    for (const d of ["home", "config", "data", "cache"]) mkdirSync(path.join(tmp, d));
    process.env.RS_E2E_TMP = tmp;
    process.env.RS_E2E_PROJECT = `E2E-${path.basename(tmp).slice("rs-e2e-".length)}`;
    process.env.RS_TEST_DEVICES = "1";
    if (win) {
      // The project index follows LOCALAPPDATA. The app's config, its WebView2 data and its
      // projects (Videos\ReactionStudio) follow the Windows known folders, which no environment
      // variable redirects: run as a throwaway user. Only this run's project is removed afterwards.
      process.env.LOCALAPPDATA = path.join(tmp, "data");
      const videos = execFileSync("powershell.exe", ["-NoProfile", "-Command", "[Environment]::GetFolderPath('MyVideos')"]);
      process.env.RS_E2E_PROJECTS = path.join(videos.toString().trim(), "ReactionStudio");
      process.env.RS_E2E_MIC = "test"; // the software test microphone (RS_TEST_DEVICES=1)
      // start without a project: the app reopens the last one it had open (Plan 4e)
      if (process.env.APPDATA) rmSync(path.join(process.env.APPDATA, "org.reactionstudio.app", "last-project.json"), { force: true });
    } else {
      process.env.HOME = path.join(tmp, "home");
      process.env.XDG_CONFIG_HOME = path.join(tmp, "config");
      process.env.XDG_DATA_HOME = path.join(tmp, "data");
      process.env.XDG_CACHE_HOME = path.join(tmp, "cache");
      process.env.RS_E2E_PROJECTS = path.join(tmp, "home", "ReactionStudio");
    }
    const fx = spawnSync(bin("rs-fixture"), [path.join(tmp, "source.mp4"), "20"], { stdio: "inherit" });
    if (fx.status !== 0) throw new Error("rs-fixture failed");
    if (!win) process.env.ALSA_CONFIG_PATH = await startMic();
  },

  beforeSession: () => {
    const args = win ? ["--native-driver", process.env.MSEDGEDRIVER!] : [];
    tauriDriver = spawn(process.env.TAURI_DRIVER!, args, { stdio: [null, process.stdout, process.stderr] });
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
