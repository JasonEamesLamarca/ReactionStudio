import { describe, expect, test } from "vitest";
import { commandFor } from "../../src/lib/shortcuts";

const key = (k: string, extra: Partial<{ ctrlKey: boolean; altKey: boolean; metaKey: boolean; tag: string }> = {}) =>
  commandFor({ key: k, ctrlKey: false, altKey: false, metaKey: false, ...extra });

describe("keyboard shortcuts", () => {
  test.each([
    [" ", "playPause"],
    ["ArrowLeft", "back5"],
    ["ArrowRight", "forward5"],
    [",", "stepBack"],
    [".", "stepForward"],
    ["r", "record"],
    ["R", "record"],
    ["p", "sessionPause"],
    ["f", "fullscreen"],
  ])("%j → %s", (k, cmd) => {
    expect(key(k)).toBe(cmd);
  });

  test("Escape leaves full screen, even while typing in a field", () => {
    expect(key("Escape")).toBe("exitFullscreen");
    expect(key("Escape", { tag: "INPUT" })).toBe("exitFullscreen");
  });

  test("unmapped keys do nothing", () => {
    expect(key("x")).toBeNull();
    expect(key("Enter")).toBeNull();
  });

  test("shortcuts with Ctrl, Alt or Meta are left to the system", () => {
    expect(key("r", { ctrlKey: true })).toBeNull();
    expect(key(" ", { altKey: true })).toBeNull();
    expect(key("f", { metaKey: true })).toBeNull();
  });

  test("typing in a text field is not a shortcut", () => {
    for (const tag of ["INPUT", "TEXTAREA", "SELECT"]) expect(key("r", { tag })).toBeNull();
    expect(key("r", { tag: "BUTTON" })).toBe("record");
  });
});
