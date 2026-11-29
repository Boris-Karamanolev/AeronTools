#!/usr/bin/env node
// Feature parity check across the three frontends: the Mac app (SwiftUI), the Windows/Linux app
// (React/Tauri) and the Steam Deck panel (Decky).
//
// Every user-facing field of the shared models must have a recorded decision in manifest.json
// for each frontend:
//   "shown"            the frontend uses the field.
//   "hidden"           the frontend must not use it (e.g. input remapping off the Mac).
//   "gated:<cap>"      the frontend uses it only behind PlatformCapabilities.<cap>.
//   "internal"         not a user-facing value on that frontend; not checked.
//
// The check fails when a model field has no entry (a new feature needs a decision for every
// frontend), when an entry names a field that no longer exists, or when a frontend's code
// disagrees with its entry.
//
// What "uses" means, and so what the check can and cannot prove. A frontend uses a field when
// the field's camelCase name appears as a whole word anywhere in its source, outside comments and
// TypeScript type declarations. Nothing ties that word to the model it came from.
//   - "hidden" is the strong half: the name appears nowhere, so the frontend can't be reading
//     the field. It can fail for nothing, when the word is there as something else (a local
//     variable, a field of another struct). SNAPSHOT_KEYS below is the way out for a struct whose
//     field names are that common.
//   - "shown" and "gated" are the weak half: they prove only that the word is in the source.
//     Another struct's field of the same name satisfies them (`name`, `connected`, `brightness`,
//     `isCharging`), and so does a write-only mention, as when a field is copied into a request
//     and never put on screen. A field that is really gone from the UI still passes while any
//     such mention is left. For "gated", the capability's name must appear somewhere too, not
//     necessarily around the field.
//   - Only the frontend's own directory is read. A field that a frontend reaches through shared
//     code (the Steam Deck panel imports ui/src/compositeSettings.ts) isn't seen there; give it
//     "internal" if the frontend has no control or readout of its own for it.
// Matching `<snapshotKey>.<field>` access paths instead was tried and left out: the frontends
// reach fields through locals (`const mouse = acc.keychronM3Mini`), destructuring, callbacks
// (`displays.map((d) => d.brightness)`) and, in Swift, key paths and bindings, so a path match
// would miss most real uses and fail "shown" fields that are plainly on screen.
//
//   node scripts/parity/check.mjs           check
//   node scripts/parity/check.mjs --report  also print each frontend's hidden and gated fields

import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { stripComments } from "./strip-comments.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const manifestPath = join(root, "scripts", "parity", "manifest.json");

/** Model structs whose fields a user sees or sets. */
const STRUCTS = {
  "core/protocols/src/models.rs": [
    "ExternalDisplayInfo",
    "BuiltinDisplayState",
    "ThermalSnapshot",
    "WattageSnapshot",
    "GameModeState",
    "CaffeineState",
    "MxMasterOptions",
    "MxMasterState",
    "MxKeyboardState",
    "LogitechGMouseState",
    "LogitechGKeyboardState",
    "KeychronM3MiniState",
    "RazerDockState",
    "SatechiHubState",
    "AppPreferences",
    "PlatformCapabilities",
  ],
  "core/protocols/src/dock_topology.rs": ["DockLayout"],
};

/**
 * Structs whose field names other structs share (`isActive`, `supported`), with the snapshot key
 * that carries them. A frontend that hides such a field must not read that key at all.
 */
const SNAPSHOT_KEYS = { GameModeState: "gameMode" };

const FRONTENDS = {
  mac: { dir: "platforms/macos/app", ext: [".swift"], skip: ["Generated"] },
  desktop: { dir: "ui/src", ext: [".ts", ".tsx"], skip: ["types.ts"] },
  deck: { dir: "platforms/steamos/decky/src", ext: [".ts", ".tsx"], skip: [] },
};

const camel = (snake) => snake.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());

/** The `pub` fields of a struct, with `#[serde(flatten)]` fields expanded as the JSON carries them. */
function structFields(text, file, name) {
  const start = text.search(new RegExp(`pub struct ${name}\\s*\\{`));
  if (start < 0) throw new Error(`${file}: struct ${name} not found`);
  const body = text.slice(text.indexOf("{", start) + 1, text.indexOf("\n}", start));
  const fields = [];
  for (const match of body.matchAll(/(#\[serde\(flatten\)\]\s*)?^\s*pub ([a-z0-9_]+)\s*:\s*([A-Za-z0-9_]+)/gm)) {
    if (match[1]) fields.push(...structFields(text, file, match[3]));
    else fields.push(match[2]);
  }
  return fields;
}

function modelFields() {
  const fields = [];
  for (const [file, structs] of Object.entries(STRUCTS)) {
    const text = readFileSync(join(root, file), "utf8");
    for (const name of structs) {
      for (const field of structFields(text, file, name)) {
        fields.push({ key: `${name}.${field}`, name: camel(field) });
      }
    }
  }
  return fields;
}

function listFiles(dir, ext, skip) {
  const out = [];
  for (const entry of readdirSync(dir)) {
    if (skip.includes(entry) || entry === "node_modules") continue;
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) out.push(...listFiles(path, ext, skip));
    else if (ext.some((e) => entry.endsWith(e))) out.push(path);
  }
  return out;
}

/** Drops comments and TypeScript type declarations, which mention fields without using them. */
function codeOnly(text, typescript) {
  // Not a regex over `//`: that also cut the rest of a line after "http://" in a string.
  const code = stripComments(text);
  if (!typescript) return code;
  const decl = /(?:export\s+)?(?:interface\s+\w+[^{]*|type\s+\w+(?:<[^>]*>)?\s*=\s*)\{/g;
  let result = "";
  let last = 0;
  for (let m = decl.exec(code); m; m = decl.exec(code)) {
    let depth = 0;
    let i = m.index + m[0].length - 1;
    for (; i < code.length; i++) {
      if (code[i] === "{") depth++;
      else if (code[i] === "}" && --depth === 0) break;
    }
    result += code.slice(last, m.index);
    last = i + 1;
    decl.lastIndex = last;
  }
  return result + code.slice(last);
}

function frontendSources() {
  const sources = {};
  for (const [id, { dir, ext, skip }] of Object.entries(FRONTENDS)) {
    sources[id] = listFiles(join(root, dir), ext, skip)
      .map((file) => codeOnly(readFileSync(file, "utf8"), !file.endsWith(".swift")))
      .join("\n");
  }
  return sources;
}

const uses = (source, name) => new RegExp(`\\b${name}\\b`).test(source);

const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
const fields = modelFields();
const sources = frontendSources();
const errors = [];

for (const { key, name } of fields) {
  const entry = manifest[key];
  if (!entry) {
    errors.push(`${key}: no entry in manifest.json. Record "shown", "hidden", "gated:<cap>" or "internal" for ${Object.keys(FRONTENDS).join(", ")}.`);
    continue;
  }
  for (const id of Object.keys(FRONTENDS)) {
    const decision = entry[id];
    const snapshotKey = decision === "hidden" ? SNAPSHOT_KEYS[key.split(".")[0]] : undefined;
    const used = uses(sources[id], snapshotKey ?? name);
    if (decision === "shown" && !used) {
      errors.push(`${key}: marked shown on ${id}, but ${FRONTENDS[id].dir} never uses ${name}.`);
    } else if (decision === "hidden" && used) {
      errors.push(`${key}: marked hidden on ${id}, but ${FRONTENDS[id].dir} uses ${snapshotKey ?? name}. Show it on every frontend, gate it behind a capability, or update manifest.json.`);
    } else if (decision?.startsWith("gated:")) {
      const cap = decision.slice("gated:".length);
      if (!fields.some((f) => f.key === `PlatformCapabilities.${cap.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`)}`)) {
        errors.push(`${key}: ${id} is gated on unknown capability ${cap}.`);
      } else if (!used) {
        errors.push(`${key}: marked gated:${cap} on ${id}, but ${FRONTENDS[id].dir} never uses ${name}.`);
      } else if (!uses(sources[id], cap)) {
        errors.push(`${key}: marked gated:${cap} on ${id}, but ${FRONTENDS[id].dir} never checks ${cap}.`);
      }
    } else if (!["shown", "hidden", "internal"].includes(decision) && !decision?.startsWith("gated:")) {
      errors.push(`${key}: ${id} has no valid decision (got ${JSON.stringify(decision)}).`);
    }
  }
}
for (const key of Object.keys(manifest)) {
  if (!key.startsWith("_") && !fields.some((f) => f.key === key)) {
    errors.push(`${key}: in manifest.json but no longer a model field. Remove the entry.`);
  }
}

if (process.argv.includes("--report")) {
  for (const id of Object.keys(FRONTENDS)) {
    const hidden = fields.filter((f) => manifest[f.key]?.[id] === "hidden").map((f) => f.key);
    const gated = fields.filter((f) => manifest[f.key]?.[id]?.startsWith("gated:")).map((f) => `${f.key} (${manifest[f.key][id]})`);
    console.log(`\n${id}: ${hidden.length} hidden, ${gated.length} gated`);
    for (const key of hidden) console.log(`  hidden  ${key}`);
    for (const key of gated) console.log(`  gated   ${key}`);
  }
  console.log();
}

if (errors.length) {
  console.error(`Feature parity check failed (${errors.length}):\n`);
  for (const error of errors) console.error(`  - ${error}`);
  process.exit(1);
}
console.log(`Feature parity check passed: ${fields.length} fields across ${Object.keys(FRONTENDS).length} frontends.`);
