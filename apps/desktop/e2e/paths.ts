import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
/** A binary of the workspace's debug build. */
export const bin = (name: string) => path.join(root, "target", "debug", name);
