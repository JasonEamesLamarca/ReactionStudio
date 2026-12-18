import { describe, expect, test } from "vitest";
import { QUIET_DB, QUIET_MS, quietTracker } from "../../src/lib/quietMic";

describe("quiet microphone", () => {
  test("the limits are -40 dB for 5 s", () => {
    expect(QUIET_DB).toBe(-40);
    expect(QUIET_MS).toBe(5000);
  });

  test("warns only after 5 s below -40 dB", () => {
    const quiet = quietTracker();
    expect(quiet(-60, 0)).toBe(false);
    expect(quiet(-55, 4999)).toBe(false);
    expect(quiet(-50, 5000)).toBe(true);
  });

  test("one loud moment starts the 5 s again", () => {
    const quiet = quietTracker();
    quiet(-60, 0);
    expect(quiet(-30, 3000)).toBe(false);
    expect(quiet(-60, 4000)).toBe(false);
    expect(quiet(-60, 8999)).toBe(false);
    expect(quiet(-60, 9000)).toBe(true);
  });

  test("reset forgets the quiet time (a new preview or recording)", () => {
    const quiet = quietTracker();
    quiet(-60, 0);
    quiet.reset();
    expect(quiet(-60, 6000)).toBe(false);
  });
});
