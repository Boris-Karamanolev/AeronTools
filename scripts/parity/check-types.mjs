#!/usr/bin/env node
// Checks ui/src/types.ts against the Rust models it mirrors. The Windows/Linux app and the Steam
// Deck panel read the engine's JSON through these types, and nothing else ties the two together.
//
// For every interface in types.ts there must be a serialized Rust struct of the same name, with
// the same fields as serde writes them (camelCase, `rename`, `skip`, `flatten`):
//   - a field serde writes must be declared, and a declared field must be one serde writes;
//   - an `Option` must be `| null` in TypeScript, and only an `Option` may be;
//   - a `?` field needs `#[serde(default)]`, the Rust side's "an older build may leave this out",
//     and a field with `skip_serializing_if` must be `?`.
// A string union in types.ts named like a Rust enum must list the same variants. Every struct in
// models.rs needs an interface unless UNTYPED below says why not.
//
//   node scripts/parity/check-types.mjs

import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const TYPES = "ui/src/types.ts";
const MODELS = "core/protocols/src/models.rs";
/** Where the structs and enums that types.ts mirrors live. */
const RUST_FILES = [
  MODELS,
  "core/protocols/src/dock_topology.rs",
  "core/protocols/src/hidpp.rs",
  "core/protocols/src/logitech_g.rs",
  "core/protocols/src/logitech_keyboard.rs",
  "core/protocols/src/razer_chroma.rs",
];
/** Structs in models.rs that types.ts leaves as `unknown` on purpose. */
const UNTYPED = {
  MonitorSettings: "the app passes saved monitor settings through unread",
  MacHotkey: "Mac only; the app passes it through unread",
  WirelessDisplaySettings: "Mac only; the app passes it through unread",
};

const snakeToCamel = (name) => name.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());
const pascalToCamel = (name) => name[0].toLowerCase() + name.slice(1);

/** The arguments of the `#[serde(...)]` attributes among `attrs`, as one comma-joined string. */
const serdeArgs = (attrs) =>
  attrs.flatMap((attr) => [...attr.matchAll(/#\[serde\(([\s\S]*?)\)\]/g)].map((m) => m[1])).join(", ");
const hasArg = (args, name) => new RegExp(`(^|,)\\s*${name}\\s*(=|,|$)`).test(args);
const argValue = (args, name) => args.match(new RegExp(`(^|,)\\s*${name}\\s*=\\s*"([^"]*)"`))?.[2];

/** The struct and enum declarations of a Rust file: `{ kind, name, serialized, fields | variants }`. */
function parseRust(file) {
  const lines = readFileSync(join(root, file), "utf8").split("\n");
  const items = {};
  let attrs = [];
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].trim();
    if (line.startsWith("#[")) attrs.push(line);
    else if (line.startsWith("//")) continue;
    else {
      const decl = line.match(/^pub (struct|enum) (\w+)\s*\{$/);
      if (decl) {
        const [, kind, name] = decl;
        const container = serdeArgs(attrs);
        const renameAll = argValue(container, "rename_all");
        if (renameAll && renameAll !== "camelCase") {
          throw new Error(`${file}: ${name} uses rename_all = "${renameAll}", which this check doesn't know`);
        }
        const item = {
          kind,
          name,
          file,
          serialized: attrs.some((attr) => /derive\([^)]*\bSerialize\b/.test(attr)),
          members: [],
        };
        let memberAttrs = [];
        for (i++; i < lines.length && lines[i] !== "}"; i++) {
          const member = lines[i].trim();
          if (member.startsWith("#[")) memberAttrs.push(member);
          // Only what serde writes has to be understood.
          if (!item.serialized || !member || member.startsWith("//") || member.startsWith("#[")) continue;
          const args = serdeArgs(memberAttrs);
          memberAttrs = [];
          const parsed =
            kind === "struct"
              ? member.match(/^(?:pub(?:\([^)]*\))?\s+)?([a-z_][a-z0-9_]*)\s*:\s*(.+?),?$/)
              : member.match(/^([A-Z]\w*)\s*(?:=\s*[^,]+)?,?$/);
          if (!parsed) throw new Error(`${file}: can't read \`${member}\` in ${name}`);
          const convert = kind === "struct" ? snakeToCamel : pascalToCamel;
          item.members.push({
            name: argValue(args, "rename") ?? (renameAll ? convert(parsed[1]) : parsed[1]),
            type: parsed[2] ?? "",
            skipped: hasArg(args, "skip") || hasArg(args, "skip_serializing"),
            flatten: hasArg(args, "flatten"),
            mayBeAbsent: hasArg(args, "skip_serializing_if"),
            hasDefault: hasArg(args, "default") || hasArg(container, "default"),
          });
        }
        items[name] = item;
      }
      attrs = [];
    }
  }
  return items;
}

/** A struct's fields as the JSON carries them: skipped ones dropped, flattened ones inlined. */
function serializedFields(rust, struct) {
  return struct.members.flatMap((field) => {
    if (field.skipped) return [];
    if (!field.flatten) return [field];
    const inner = rust[field.type];
    if (!inner) throw new Error(`${struct.file}: ${struct.name} flattens ${field.type}, which wasn't found`);
    return serializedFields(rust, inner);
  });
}

/** The interfaces and string unions of types.ts. */
function parseTypes() {
  const text = readFileSync(join(root, TYPES), "utf8")
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/\/\/.*$/gm, "");
  const interfaces = {};
  for (const decl of text.matchAll(/export interface (\w+)(?:\s+extends\s+([\w\s,]+?))?\s*\{/g)) {
    // The body runs to the matching brace; members end at a `;` outside any nested braces.
    const fields = [];
    let depth = 1;
    let member = "";
    for (let i = decl.index + decl[0].length; depth > 0; i++) {
      const ch = text[i];
      if (ch === "{") depth++;
      if (ch === "}") depth--;
      if (depth === 0) break;
      if (ch === ";" && depth === 1) {
        const parsed = member.trim().match(/^(\w+)(\?)?\s*:\s*([\s\S]+)$/);
        if (!parsed) throw new Error(`${TYPES}: can't read \`${member.trim()}\` in ${decl[1]}`);
        fields.push({
          name: parsed[1],
          optional: Boolean(parsed[2]),
          nullable: /(^|\|)\s*null\s*(\||$)/.test(parsed[3]),
        });
        member = "";
      } else member += ch;
    }
    interfaces[decl[1]] = { fields, parents: decl[2]?.split(",").map((p) => p.trim()) ?? [] };
  }
  const unions = {};
  for (const [, name, body] of text.matchAll(/export type (\w+)\s*=([^;]+);/g)) {
    const parts = body.split("|").map((part) => part.trim()).filter(Boolean);
    if (parts.every((part) => /^"[^"]*"$/.test(part))) unions[name] = parts.map((part) => part.slice(1, -1));
  }
  return { interfaces, unions };
}

function interfaceFields(interfaces, name) {
  const { fields, parents } = interfaces[name];
  return [...parents.flatMap((parent) => interfaceFields(interfaces, parent)), ...fields];
}

const rust = Object.assign({}, ...RUST_FILES.map(parseRust));
const { interfaces, unions } = parseTypes();
const errors = [];

for (const name of Object.keys(interfaces)) {
  const struct = rust[name];
  if (struct?.kind !== "struct" || !struct.serialized) {
    errors.push(`${name}: declared in types.ts, but no serialized Rust struct has that name.`);
    continue;
  }
  const written = serializedFields(rust, struct);
  const declared = interfaceFields(interfaces, name);
  for (const field of written) {
    const ts = declared.find((f) => f.name === field.name);
    const where = `${name}.${field.name}`;
    const optional = field.type.startsWith("Option<");
    if (!ts) {
      errors.push(`${where}: ${struct.file} serializes it, but types.ts doesn't declare it.`);
    } else if (optional && !ts.nullable) {
      errors.push(`${where}: an Option in Rust, so types.ts must allow null.`);
    } else if (!optional && ts.nullable) {
      errors.push(`${where}: allows null in types.ts, but isn't an Option in Rust.`);
    } else if (ts.optional && !field.hasDefault && !field.mayBeAbsent) {
      errors.push(`${where}: optional (?) in types.ts, but Rust always writes it and has no #[serde(default)] for it.`);
    } else if (field.mayBeAbsent && !ts.optional) {
      errors.push(`${where}: Rust can leave it out (skip_serializing_if), so types.ts must mark it optional (?).`);
    }
  }
  for (const field of declared) {
    if (!written.some((f) => f.name === field.name)) {
      errors.push(`${name}.${field.name}: declared in types.ts, but ${struct.file} doesn't serialize it.`);
    }
  }
}

for (const [name, values] of Object.entries(unions)) {
  const variants = rust[name]?.kind === "enum" ? rust[name].members.map((m) => m.name) : null;
  if (!variants) continue;
  for (const variant of variants) {
    if (!values.includes(variant)) errors.push(`${name}: types.ts is missing the variant "${variant}".`);
  }
  for (const value of values) {
    if (!variants.includes(value)) errors.push(`${name}: "${value}" in types.ts is not a variant in ${rust[name].file}.`);
  }
}

const models = parseRust(MODELS);
for (const struct of Object.values(models)) {
  if (struct.kind !== "struct" || !struct.serialized) continue;
  if (UNTYPED[struct.name] && interfaces[struct.name]) {
    errors.push(`${struct.name}: has an interface now, so remove it from UNTYPED in check-types.mjs.`);
  } else if (!UNTYPED[struct.name] && !interfaces[struct.name]) {
    errors.push(`${struct.name}: a model in ${MODELS} with no interface in types.ts. Add one, or list it in UNTYPED in check-types.mjs with the reason.`);
  }
}
for (const name of Object.keys(UNTYPED)) {
  if (!models[name]) errors.push(`${name}: listed in UNTYPED in check-types.mjs but no longer a model. Remove it.`);
}

if (errors.length) {
  console.error(`types.ts doesn't match the Rust models (${errors.length}):\n`);
  for (const error of errors) console.error(`  - ${error}`);
  process.exit(1);
}
console.log(
  `types.ts matches the Rust models: ${Object.keys(interfaces).length} interfaces, ${Object.keys(unions).filter((name) => rust[name]).length} enums.`
);
