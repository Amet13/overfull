#!/usr/bin/env node
// Prints each pre-release version that a diff of pnpm-lock.yaml adds, one `name@version`
// per line, and nothing when it adds none. automerge.sh uses
// it (through .github/scripts/prerelease-guard.sh) so that an `automerge` pull request
// never brings a beta into main: pnpm's minimumReleaseAge only looks at a version's age,
// and a peer range such as `^1.7.1 || 2.0.0-beta.2` lets pnpm pick the beta (issue 127).
//
//   git diff base head -- pnpm-lock.yaml | node scripts/lockfile-prereleases.mjs
//   node scripts/lockfile-prereleases.mjs <diff file>
//
// A version counts as added when an added line names it and no removed line does (a
// version that only moves inside the file is not new). With `diff --git` headers, only
// the sections for a pnpm-lock.yaml are read.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

/** A pre-release version, as the issue defines it: `-(alpha|beta|rc|canary|next)`. */
export const PRERELEASE = /-(alpha|beta|rc|canary|next)\b/;

const NAME = String.raw`(@[\w.-]+\/[\w.-]+|[\w.-]+)`;
const VERSION = String.raw`(\d+\.\d+\.\d+-[\w.+-]+)`;
// `name@version` anywhere: package and snapshot keys (`  '@emnapi/core@2.0.0-beta.2':`)
// and the peers in parentheses (`version: 0.9.12(@emnapi/runtime@2.0.0-beta.2)`).
const AT = new RegExp(String.raw`(?:^|[\s'(])${NAME}@${VERSION}`, "g");
// `      '@emnapi/core': 2.0.0-beta.2` (a dependency of a snapshot). An importer's own
// `version:` line is left out: its package appears as a key, which AT finds.
const DEP = new RegExp(
    String.raw`^\s*'?${NAME}'?:\s+'?${VERSION}(?:\(|'|\s*$)`,
);

/** The `name@version` pre-release versions a line names (empty for most lines). */
function versionsOf(line) {
    const found = [];
    for (const m of line.matchAll(AT))
        if (PRERELEASE.test(m[2])) found.push(`${m[1]}@${m[2]}`);
    const m = DEP.exec(line);
    if (
        m &&
        m[1] !== "version" &&
        m[1] !== "specifier" &&
        PRERELEASE.test(m[2])
    )
        found.push(`${m[1]}@${m[2]}`);
    return found;
}

/** Each pre-release `name@version` the diff adds, sorted and without repeats. */
export function addedPrereleases(diff) {
    const added = new Set();
    const removed = new Set();
    const lines = diff.split(/\r?\n/);
    const headers = lines.some((l) => l.startsWith("diff --git "));
    let inLock = !headers;
    for (const line of lines) {
        if (line.startsWith("diff --git ")) {
            inLock = /(^|\/)pnpm-lock\.yaml$/.test(
                line.split(" ").at(-1) ?? "",
            );
            continue;
        }
        if (!inLock || line.startsWith("+++") || line.startsWith("---"))
            continue;
        if (line.startsWith("+"))
            for (const v of versionsOf(line.slice(1))) added.add(v);
        else if (line.startsWith("-"))
            for (const v of versionsOf(line.slice(1))) removed.add(v);
    }
    return [...added].filter((v) => !removed.has(v)).sort();
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
    const file = process.argv[2];
    const diff = readFileSync(file ?? 0, "utf8");
    for (const v of addedPrereleases(diff)) console.log(v);
}
