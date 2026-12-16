import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const target = process.env.CARGO_TARGET_DIR ?? path.join(root, "target");
/** A binary of the workspace's debug build. */
export const bin = (name: string) =>
  path.join(target, "debug", process.platform === "win32" ? `${name}.exe` : name);
