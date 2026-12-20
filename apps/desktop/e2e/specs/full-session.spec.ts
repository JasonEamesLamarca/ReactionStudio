// A whole session through the real app: create a project from a 20 s barcode + tone source, record
// with the barcode test camera and the virtual mic while playing, pausing, seeking and changing
// speed, export reaction + combined, then check the files.
import { browser, $, $$, expect } from "@wdio/globals";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";
import { bin } from "../paths";

const tmp = () => process.env.RS_E2E_TMP!;
const sleep = (ms: number) => browser.pause(ms);

async function click(text: string) {
  const b = await $(`button=${text}`);
  await b.waitForClickable({ timeout: 20_000 });
  await b.click();
}

/** Standard deviation of the grey levels in the top quarter of the screen (where the stage is). */
function stageContrast(): number {
  if (process.platform === "win32") return Number(execFileSync(bin("rs-screen-contrast")).toString());
  const shot = path.join(tmp(), "screen.png");
  execFileSync("import", ["-window", "root", shot]);
  const out = execFileSync("convert", [shot, "-gravity", "North", "-crop", "100%x25%+0+0", "+repage", "-colorspace", "Gray", "-format", "%[fx:standard_deviation]", "info:"]);
  return Number(out.toString());
}

type Entry = { t: number; ev: string | Record<string, Record<string, number>> };
const kind = (e: Entry) => (typeof e.ev === "string" ? e.ev : Object.keys(e.ev)[0]);

describe("ReactionStudio", () => {
  it("records a session with player actions, exports it and keeps sync", async () => {
    // The window starts without a project; New project… opens the wizard (Plan 4e)
    await click("New project…");
    await $("#psource").waitForExist({ timeout: 30_000 });
    await $("#psource").setValue(path.join(tmp(), "source.mp4"));
    await browser.keys("Tab");
    await $("#pname").clearValue();
    await $("#pname").setValue(process.env.RS_E2E_PROJECT!);
    await click("Next");
    // devices step: the test camera and mic are previewed, then the project is created
    await $("#wizard-camera").waitForExist({ timeout: 30_000 });
    await click("Next");
    await click("Create and open");
    // Layout A: the panels are in a drawer under the slim bar, closed unless remembered open
    const panels = await $("button=Panels");
    await panels.waitForClickable({ timeout: 30_000 });
    if ((await panels.getAttribute("aria-expanded")) !== "true") await panels.click();
    await $("#camera-picker").waitForExist({ timeout: 30_000 });

    // Studio: the barcode test camera and the test mic (Linux: the virtual ALSA mic `rs_test`)
    await $("#camera-picker").selectByAttribute("value", "test-barcode");
    const mics = await $$("#mic-picker option");
    let mic = "";
    for (const o of mics) {
      const v = await o.getAttribute("value");
      if (v === process.env.RS_E2E_MIC || (!process.env.RS_E2E_MIC && v?.includes("rs_test"))) mic = v;
    }
    expect(mic).not.toBe("");
    await $("#mic-picker").selectByAttribute("value", mic);

    await click("Record");
    await $('[data-testid="rec"]').waitForDisplayed({ timeout: 10_000 });
    await click("Play");
    await sleep(3000);
    // optional picture of the whole window for a look at the layout (Linux, ImageMagick)
    if (process.env.RS_E2E_SHOT && process.platform !== "win32") execFileSync("import", ["-window", "root", process.env.RS_E2E_SHOT]);
    await click("Pause");
    await sleep(2000);
    await browser.execute(() => {
      const el = document.querySelector('input[aria-label="Position"]') as HTMLInputElement;
      el.value = "1000";
      el.dispatchEvent(new Event("change", { bubbles: true }));
    });
    await sleep(300);
    const speed = await $("label*=Speed").$("select");
    await speed.selectByAttribute("value", "2");
    await sleep(300);
    await click("Play");
    await sleep(1500);
    const contrast = stageContrast();
    await sleep(1500);
    await click("Stop");
    await $('[data-testid="rec"]').waitForDisplayed({ reverse: true, timeout: 20_000 });
    expect(contrast).toBeGreaterThan(0.02);

    // Export reaction + combined
    await $("button=Export").click();
    await $("label*=Reaction video").$("input").click();
    await click("Start export");
    await browser.waitUntil(async () => (await $$("li*=Done")).length >= 2, {
      timeout: 240_000,
      timeoutMsg: "exports did not finish",
    });

    // the files
    const proj = path.join(process.env.RS_E2E_PROJECTS!, process.env.RS_E2E_PROJECT!);
    const sid = JSON.parse(readFileSync(path.join(proj, "project.json"), "utf8")).sessions[0] as string;
    const sdir = path.join(proj, "sessions", sid);
    const journal = readFileSync(path.join(sdir, "journal.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l) as Entry);
    const actions = journal.map(kind).filter((k) => ["Play", "Pause", "Seek", "Rate"].includes(k));
    expect(actions).toEqual(["Play", "Pause", "Seek", "Rate", "Play"]);
    const seek = journal.find((e) => kind(e) === "Seek")!.ev as Record<string, Record<string, number>>;
    expect(Math.abs(seek.Seek.to / 1e9 - 1)).toBeLessThan(0.1);
    expect(kind(journal[journal.length - 1])).toBe("Stop");

    const exportsDir = path.join(proj, "exports");
    const info = JSON.parse(execFileSync(bin("reactionstudio"), ["media", "inspect", path.join(exportsDir, "combined.mp4"), "--json"]).toString());
    const audio = (info.streams as { kind: string; default: boolean }[]).filter((s) => s.kind === "audio");
    expect(audio.length).toBe(3);
    // the mix is track 1 and the default (ADR-0009)
    expect(audio.map((s) => s.default)).toEqual([true, false, false]);

    const sync = execFileSync(bin("rs-sync-check"), [sdir, path.join(exportsDir, "combined.mp4"), path.join(exportsDir, "reaction.mp4")]).toString();
    console.log("sync:", sync);
    expect(JSON.parse(sync).ok).toBe(true);
  });
});
