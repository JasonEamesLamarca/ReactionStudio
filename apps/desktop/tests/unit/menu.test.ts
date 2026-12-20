import { describe, expect, it } from "vitest";
import { ITEM_IDS, MENU, menuLabels, menuState, type MenuInputs } from "../../src/lib/menu";

const base: MenuInputs = {
  hasProject: true,
  hasVideo: true,
  hasSession: true,
  recording: false,
  previewing: false,
  jobsRunning: false,
  panel: "record",
  settings: { theme: "system", advanced: false, auto_transcribe: true },
};

describe("menu", () => {
  it("has the owner's menus first, in order", () => {
    expect(MENU.map((m) => m.id)).toEqual(["file", "edit", "view", "record", "jobs", "options", "help"]);
  });

  it("labels every menu and item through the translator", () => {
    const l = menuLabels((k) => `<${k}>`);
    expect(l.file).toBe("<menu.file>");
    expect(l["view.audio"]).toBe("<panel.audio>");
    expect(Object.keys(l).length).toBe(MENU.length + ITEM_IDS.length);
  });

  it("without a project only project-free items are enabled", () => {
    const { enabled } = menuState({ ...base, hasProject: false, hasVideo: false, hasSession: false });
    expect(enabled["file.new"]).toBe(true);
    expect(enabled["file.open"]).toBe(true);
    expect(enabled["options.preferences"]).toBe(true);
    for (const id of ["file.close", "file.export", "edit.audio", "view.export", "record.toggle", "jobs.transcribe"]) {
      expect(enabled[id], id).toBe(false);
    }
  });

  it("while recording, project changes are disabled and pause is enabled", () => {
    const { enabled } = menuState({ ...base, recording: true });
    expect(enabled["file.new"]).toBe(false);
    expect(enabled["file.open"]).toBe(false);
    expect(enabled["file.close"]).toBe(false);
    expect(enabled["record.pause"]).toBe(true);
    expect(enabled["record.toggle"]).toBe(true);
    expect(enabled["record.preview"]).toBe(false);
  });

  it("checks the open panel, the options and the theme", () => {
    const { checked } = menuState({ ...base, panel: "audio", settings: { theme: "dark", advanced: true, auto_transcribe: false } });
    expect(checked["view.audio"]).toBe(true);
    expect(checked["view.record"]).toBe(false);
    expect(checked["options.advanced"]).toBe(true);
    expect(checked["options.autoTranscribe"]).toBe(false);
    expect(checked["options.themeDark"]).toBe(true);
    expect(checked["options.themeSystem"]).toBe(false);
  });

  it("Open Recent is enabled only with recent projects and not while recording; Manage is free", () => {
    expect(menuState({ ...base, hasProject: false, recentCount: 0 }).enabled["file.recent"]).toBe(false);
    expect(menuState({ ...base, hasProject: false, recentCount: 2 }).enabled["file.recent"]).toBe(true);
    expect(menuState({ ...base, recentCount: 2, recording: true }).enabled["file.recent"]).toBe(false);
    expect(menuState({ ...base, hasProject: false }).enabled["file.manage"]).toBe(true);
    expect(menuState({ ...base, recording: true }).enabled["file.manage"]).toBe(false);
  });

  it("cancel all is enabled only while a job runs", () => {
    expect(menuState(base).enabled["jobs.cancelAll"]).toBe(false);
    expect(menuState({ ...base, jobsRunning: true }).enabled["jobs.cancelAll"]).toBe(true);
  });
});
