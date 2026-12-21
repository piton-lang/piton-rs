// This module maps the instruction tree onto the source tree of the
// application.
//
// The instruction tree mirrors the source tree approximately. An instruction
// attaches to the closest implementation scope that exists. If the matching
// directory under `codeRoot` does not exist, placement goes up until it finds
// one. It stops at `codeRoot`.

import { join, normalize, parent, stripPrefix } from "./paths";

/** The directory under `codeRoot` that an instruction's guidance goes to,
 * or null when not even `codeRoot` exists. */
// piton: InstructionMapping
export function place(
  sourcePath: string,
  instructionRoot: string,
  codeRoot: string,
  exists: (path: string) => boolean,
): string | null {
  const relative = stripPrefix(sourcePath, instructionRoot);
  if (relative === null) return null;
  let directory = parent(relative) ?? "";
  for (;;) {
    const candidate = normalize(join(codeRoot, directory));
    if (exists(candidate)) return candidate;
    if (directory === "") return null;
    directory = parent(directory) ?? "";
  }
}

/** Gives true if `sourcePath` is under `instructionRoot`. */
export function isInstructionSource(sourcePath: string, instructionRoot: string): boolean {
  return stripPrefix(sourcePath, instructionRoot) !== null;
}
