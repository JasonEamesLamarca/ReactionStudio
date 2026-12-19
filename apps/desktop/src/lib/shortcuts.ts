export type Command = "playPause" | "back5" | "forward5" | "stepBack" | "stepForward" | "record" | "sessionPause" | "fullscreen" | "exitFullscreen" | "videoOnly";

export type KeyInput = { key: string; ctrlKey: boolean; altKey: boolean; metaKey: boolean; tag?: string };

const MAP: Record<string, Command> = {
  " ": "playPause",
  ArrowLeft: "back5",
  ArrowRight: "forward5",
  ",": "stepBack",
  ".": "stepForward",
  r: "record",
  p: "sessionPause",
  f: "fullscreen",
  v: "videoOnly",
};

const TYPING = new Set(["INPUT", "TEXTAREA", "SELECT"]);

/** The command for a key press, or null (modifier held, typing in a field, or not mapped). */
export function commandFor(e: KeyInput): Command | null {
  if (e.ctrlKey || e.altKey || e.metaKey) return null;
  // Esc always leaves full screen, also while typing (full screen hides the window's own buttons)
  if (e.key === "Escape") return "exitFullscreen";
  if (e.tag && TYPING.has(e.tag.toUpperCase())) return null;
  const k = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  return MAP[k] ?? null;
}
