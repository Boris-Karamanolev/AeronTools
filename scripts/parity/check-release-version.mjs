#!/usr/bin/env node
// Checks that a release tag names the version every build records. The tag only names the
// release; each app takes its version from its own file, so a tag pushed before the bump would
// publish builds that all report the last version.
//
//   node scripts/parity/check-release-version.mjs 1.1.18     the tag, without its leading "v"
//   node scripts/parity/check-release-version.mjs            only checks the files agree

import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const read = (file) => readFileSync(join(root, file), "utf8");
const json = (file) => JSON.parse(read(file)).version;

/** The `version` under `[workspace.package]` in the root Cargo.toml, which every crate inherits. */
function workspaceVersion(file) {
  const section = read(file).match(/^\[workspace\.package\]\n([\s\S]*?)(?=^\[|(?![\s\S]))/m)?.[1];
  return section?.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
}

/** Every `MARKETING_VERSION` in the Xcode project: one per target and configuration. */
function marketingVersions(file) {
  return [...read(file).matchAll(/MARKETING_VERSION = ([^;]+);/g)].map((m) => m[1].trim().replace(/^"|"$/g, ""));
}

const PBXPROJ = "AeronTools.xcodeproj/project.pbxproj";
const marketing = marketingVersions(PBXPROJ);
/** Where each build takes its version from: [file, what it is, the version found]. */
const recorded = [
  ["ui/package.json", "desktop UI", json("ui/package.json")],
  ["ui/src-tauri/tauri.conf.json", "Windows/Linux app", json("ui/src-tauri/tauri.conf.json")],
  ["Cargo.toml", "Rust workspace", workspaceVersion("Cargo.toml")],
  ["platforms/steamos/decky/package.json", "Steam Deck panel", json("platforms/steamos/decky/package.json")],
  ...(marketing.length > 0 ? marketing : [undefined]).map((version) => [PBXPROJ, "Mac app MARKETING_VERSION", version]),
];

const tag = process.argv[2]?.replace(/^v/, "");
const wanted = tag ?? recorded[0][2];
const errors = [];
for (const [file, what, version] of recorded) {
  if (version === undefined) errors.push(`${file}: no version found for the ${what}.`);
  else if (version !== wanted) errors.push(`${file}: the ${what} is ${version}, not ${wanted}.`);
}

if (errors.length) {
  console.error(
    tag
      ? `Tag v${tag} doesn't match the versions in the tree (${errors.length}):\n`
      : `The versions in the tree don't agree (${errors.length}):\n`
  );
  for (const error of errors) console.error(`  - ${error}`);
  console.error("\nBump every file to the release's version, then tag that commit.");
  process.exit(1);
}
console.log(`Version ${wanted} in all ${recorded.length} places${tag ? `, as tag v${tag} says` : ""}.`);
