import { describe, expect, it } from "vitest";
import { CLIP_HOLD_MS, clipTracker } from "../../src/lib/clipping";

describe("clipTracker", () => {
  it("shows when the clipped count rises and hides CLIP_HOLD_MS after it stops rising", () => {
    const c = clipTracker();
    expect(c(0, 0)).toBe(false);
    expect(c(0, 1000)).toBe(false);
    expect(c(12, 1100)).toBe(true);
    expect(c(12, 1100 + CLIP_HOLD_MS - 1)).toBe(true);
    expect(c(12, 1100 + CLIP_HOLD_MS)).toBe(false);
    expect(c(40, 9000)).toBe(true);
  });

  it("a count that starts above zero (a running session) is not new clipping", () => {
    const c = clipTracker();
    expect(c(500, 0)).toBe(false);
    expect(c(500, 2000)).toBe(false);
    expect(c(501, 2100)).toBe(true);
  });

  it("reset forgets the last count", () => {
    const c = clipTracker();
    c(10, 0);
    c.reset();
    expect(c(10, 100)).toBe(false);
  });

  it("a missing count (older back end) never warns", () => {
    const c = clipTracker();
    expect(c(undefined, 0)).toBe(false);
    expect(c(undefined, 100)).toBe(false);
  });
});
