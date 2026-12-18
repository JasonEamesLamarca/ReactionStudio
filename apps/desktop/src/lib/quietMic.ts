/** Below this peak level the microphone counts as quiet (dBFS). */
export const QUIET_DB = -40;
/** How long it has to stay quiet before the warning shows. */
export const QUIET_MS = 5000;

export type QuietTracker = ((peakDb: number, nowMs: number) => boolean) & { reset: () => void };

/** Feed it each microphone peak with the time; it says whether the mic has been quiet for QUIET_MS. */
export function quietTracker(): QuietTracker {
  let since: number | null = null;
  const track = (peakDb: number, nowMs: number) => {
    if (peakDb >= QUIET_DB) {
      since = null;
      return false;
    }
    since ??= nowMs;
    return nowMs - since >= QUIET_MS;
  };
  return Object.assign(track, { reset: () => (since = null) });
}
