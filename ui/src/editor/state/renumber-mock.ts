import { assignIds } from "../../fake/backend";
import type { Library } from "../api";

/** A `saveLibrary` mock that renumbers unknown ids like Rust: the shared fake's `assignIds`. */
export function renumbering(initial: Library) {
  let prev = initial;
  return async (l: Library): Promise<Library> => (prev = assignIds(prev, l));
}
