/** How long the clipping warning stays after the clipped-sample count stops rising. */
export const CLIP_HOLD_MS = 3000;

export type ClipTracker = ((clipped: number | undefined, nowMs: number) => boolean) & { reset: () => void };

/** Feed it the microphone's clipped-sample count (it only grows) with the time; it says whether the
 * microphone clipped within the last CLIP_HOLD_MS. The first count seen is the baseline. */
export function clipTracker(): ClipTracker {
  let last: number | null = null;
  let at: number | null = null;
  const track = (clipped: number | undefined, nowMs: number) => {
    if (clipped === undefined) return false;
    if (last !== null && clipped > last) at = nowMs;
    last = clipped;
    return at !== null && nowMs - at < CLIP_HOLD_MS;
  };
  return Object.assign(track, {
    reset: () => {
      last = null;
      at = null;
    },
  });
}
