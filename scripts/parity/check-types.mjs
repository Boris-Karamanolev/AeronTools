#!/usr/bin/env node
// Checks the TypeScript the frontends share against the Rust it mirrors. The Windows/Linux app and
// the Steam Deck panel read the engine's JSON, and write their changes to it, through these types,
// and nothing else ties the two sides together.
//
// What the engine answers with: for every interface in ui/src/types.ts there must be a serialized
// Rust struct of the same name, with the same fields as serde writes them (camelCase, `rename`,
// `skip`, `flatten`):
//   - a field serde writes must be declared, and a declared field must be one serde writes;
//   - the types must agree: a Rust integer or float is `number`, `String` is `string`, `bool` is
//     `boolean`, a `Vec` is an array, a `HashMap` is a `Record<string, …>`, and a struct or enum
//     is the type of the same name (or, for an enum, the same string literals written out);
//   - an `Option` must be `| null` in TypeScript, and only an `Option` may be;
//   - a `?` field needs `#[serde(default)]`, the Rust side's "an older build may leave this out",
//     and a field with `skip_serializing_if` must be `?`.
// A string union in types.ts named like a Rust enum must list the same variants. Every struct in
// models.rs needs an interface unless UNTYPED below says why not.
//
// What the frontends ask for: the `Action` union in types.ts must list the variants of the
// `Action` enum in core/daemon/src/action.rs, each with the same fields and types. A `?` field
// needs `#[serde(default)]` or an `Option` there.
//
// Where the Steam Deck panel posts: `RouteBodies` in platforms/steamos/decky/src/routes.ts must
// list the `ROUTES` of core/daemon/src/lib.rs, each with the body of the action it decodes into.
//
// The Rust is read line by line, not parsed. An item this can't read (a generic, a tuple struct,
// a `where` clause, two items of one name) is an error when serde derives are on it, so nothing
// the JSON carries is skipped in silence.
//
//   node scripts/parity/check-types.mjs

import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { stripComments } from "./strip-comments.mjs";

// Source this check can't read is reported as one line, like a mismatch, not as a stack trace.
process.on("uncaughtException", (error) => {
  console.error(`check-types.mjs can't read the source: ${error.message}`);
  process.exit(1);
});

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const TYPES = "ui/src/types.ts";
const MODELS = "core/protocols/src/models.rs";
const ACTIONS = "core/daemon/src/action.rs";
const DAEMON = "core/daemon/src/lib.rs";
const DECK_ROUTES = "platforms/steamos/decky/src/routes.ts";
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
/** Rust structs that types.ts spells with another struct's interface. The two must serialize alike. */
const SAME_AS = { RazerRgb: "RgbColor" };
/** Rust enums that types.ts leaves as a plain `string`. */
const LOOSE_ENUMS = {
  AccessoryConnection: "the app only labels it, and has a label for a value it doesn't know",
};
/** Routes the daemon registers outside `ROUTES`, which take no body, and the action each runs. */
const BODYLESS_ROUTES = { "/api/refresh": "refresh" };

const NUMBERS = new Set(
  ["u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64"]
);

const read = (file) => readFileSync(join(root, file), "utf8");
const snakeToCamel = (name) => name.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());
const pascalToCamel = (name) => name[0].toLowerCase() + name.slice(1);

/** The arguments of the `#[serde(...)]` attributes among `attrs`, as one comma-joined string. */
const serdeArgs = (attrs) =>
  attrs.flatMap((attr) => [...attr.matchAll(/#\[serde\(([\s\S]*?)\)\]/g)].map((m) => m[1])).join(", ");
const hasArg = (args, name) => new RegExp(`(^|,)\\s*${name}\\s*(=|,|$)`).test(args);
const argValue = (args, name) => args.match(new RegExp(`(^|,)\\s*${name}\\s*=\\s*"([^"]*)"`))?.[2];
const derives = (attrs, trait) => attrs.some((attr) => new RegExp(`derive\\([^)]*\\b${trait}\\b`).test(attr));

/** `text` cut at each `separator` that is outside every bracket. */
function splitTop(text, separator) {
  const parts = [];
  let depth = 0;
  let part = "";
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    // The `>` of an arrow closes nothing.
    if ("<({[".includes(ch)) depth++;
    else if (">)}]".includes(ch) && text[i - 1] !== "=") depth--;
    if (ch === separator && depth === 0) {
      parts.push(part);
      part = "";
    } else part += ch;
  }
  parts.push(part);
  return parts.map((p) => p.trim()).filter(Boolean);
}

/** The text between the bracket at `open` and the one that closes it. */
function bracketed(text, open) {
  let depth = 0;
  for (let i = open; i < text.length; i++) {
    if ("({".includes(text[i])) depth++;
    else if (")}".includes(text[i]) && --depth === 0) return text.slice(open + 1, i);
  }
  throw new Error(`unclosed bracket at offset ${open}`);
}

/** The struct and enum declarations of a Rust file: `{ kind, name, serialized, serde, members }`. */
function parseRust(file) {
  const lines = read(file).split("\n");
  const items = [];
  let attrs = [];
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].trim();
    if (line.startsWith("#[")) attrs.push(line);
    else if (line.startsWith("//")) continue;
    else {
      // `pub`, `pub(crate)` and private items alike: serde writes them all the same way.
      const decl = line.match(/^(?:pub(?:\([^)]*\))?\s+)?(struct|enum)\s+(\w+)\s*(.*)$/);
      if (decl) {
        const [, kind, name, rest] = decl;
        const serialized = derives(attrs, "Serialize");
        const serde = serialized || derives(attrs, "Deserialize");
        if (rest !== "{") {
          // A generic, a tuple or unit struct, a `where` clause, or a body opened on another line.
          if (serde) {
            throw new Error(
              `${file}: \`${line}\` derives serde, but this check reads only \`struct Name {\` and \`enum Name {\`. ` +
                "Write it in that form, or teach check-types.mjs to read it."
            );
          }
          attrs = [];
          continue;
        }
        const container = serdeArgs(attrs);
        const renameAll = argValue(container, "rename_all");
        if (renameAll && renameAll !== "camelCase") {
          throw new Error(`${file}: ${name} uses rename_all = "${renameAll}", which this check doesn't know`);
        }
        const item = { kind, name, file, serialized, serde, members: [] };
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
        items.push(item);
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

/** One `name?: type` member of an interface or object type. */
function parseTsField(member, where) {
  const parsed = member.trim().match(/^(\w+)(\?)?\s*:\s*([\s\S]+)$/);
  if (!parsed) throw new Error(`${where}: can't read \`${member.trim()}\``);
  const type = parsed[3].replace(/\s+/g, " ").trim();
  return {
    name: parsed[1],
    optional: Boolean(parsed[2]),
    type,
    nullable: splitTop(type, "|").includes("null"),
  };
}

/** The interfaces, string unions and `Action` union of types.ts. */
function parseTypes() {
  const text = stripComments(read(TYPES));
  const interfaces = {};
  for (const decl of text.matchAll(/export interface (\w+)(?:\s+extends\s+([\w\s,]+?))?\s*\{/g)) {
    // The body runs to the matching brace; members end at a `;` outside any nested braces.
    const body = bracketed(text, decl.index + decl[0].length - 1);
    interfaces[decl[1]] = {
      fields: splitTop(body, ";").map((member) => parseTsField(member, `${TYPES}: ${decl[1]}`)),
      parents: decl[2]?.split(",").map((p) => p.trim()) ?? [],
    };
  }
  const unions = {};
  for (const [, name, body] of text.matchAll(/export type (\w+)\s*=([^;]+);/g)) {
    const parts = body.split("|").map((part) => part.trim()).filter(Boolean);
    if (parts.every((part) => /^"[^"]*"$/.test(part))) unions[name] = parts.map((part) => part.slice(1, -1));
  }
  return { interfaces, unions, actions: parseActionUnion(text) };
}

function interfaceFields(interfaces, name) {
  const { fields, parents } = interfaces[name];
  return [...parents.flatMap((parent) => interfaceFields(interfaces, parent)), ...fields];
}

/** The members of `export type Action`: `{ name: { fields, intersects } }`. */
function parseActionUnion(text) {
  const start = text.match(/export type Action\s*=/);
  if (!start) throw new Error(`${TYPES}: no \`export type Action\``);
  // The declaration runs to the first `;` outside every bracket.
  const declaration = splitTop(text.slice(start.index + start[0].length), ";")[0];
  const actions = {};
  for (let member of splitTop(declaration, "|")) {
    if (member.startsWith("(") && member.endsWith(")")) member = member.slice(1, -1).trim();
    const [object, ...intersects] = splitTop(member, "&");
    if (!object.startsWith("{") || !object.endsWith("}")) {
      throw new Error(`${TYPES}: can't read the Action member \`${member}\`; expected \`{ type: "…"; … }\``);
    }
    const fields = splitTop(object.slice(1, -1), ";").map((field) => parseTsField(field, `${TYPES}: Action`));
    const tag = fields.find((field) => field.name === "type")?.type.match(/^"(\w+)"$/)?.[1];
    if (!tag) throw new Error(`${TYPES}: the Action member \`${member}\` has no \`type: "…"\``);
    if (actions[tag]) throw new Error(`${TYPES}: Action lists "${tag}" twice`);
    actions[tag] = { fields: fields.filter((field) => field.name !== "type"), intersects };
  }
  return actions;
}

/** The variants of the Rust `Action` enum: `{ name: { fields } | { newtype } }`, named as serde reads them. */
function parseActionEnum() {
  const text = read(ACTIONS);
  const decl = text.match(/((?:^[ \t]*(?:#\[.*\]|\/\/.*)\n)*)^pub enum Action \{/m);
  if (!decl) throw new Error(`${ACTIONS}: no \`pub enum Action {\``);
  const container = serdeArgs(decl[1].split("\n"));
  for (const [arg, wanted] of [["tag", "type"], ["rename_all", "camelCase"], ["rename_all_fields", "camelCase"]]) {
    if (argValue(container, arg) !== wanted) {
      throw new Error(`${ACTIONS}: Action must have #[serde(${arg} = "${wanted}")] for this check to read it`);
    }
  }
  /** Splits the leading `#[...]` attributes off a variant or a field. */
  const withAttrs = (entry, where) => {
    const attrs = [];
    let rest = entry;
    for (let m = rest.match(/^#\[/); m; m = rest.match(/^#\[/)) {
      let depth = 0;
      let end = 1;
      for (; end < rest.length; end++) {
        if (rest[end] === "[") depth++;
        else if (rest[end] === "]" && --depth === 0) break;
      }
      attrs.push(rest.slice(0, end + 1));
      rest = rest.slice(end + 1).trim();
    }
    const args = serdeArgs(attrs);
    for (const arg of splitTop(args, ",")) {
      const name = arg.split("=")[0].trim();
      if (name !== "default" && name !== "rename") {
        throw new Error(`${ACTIONS}: ${where} has #[serde(${arg})], which this check doesn't know`);
      }
    }
    return { rest, args };
  };

  const body = stripComments(bracketed(text, decl.index + decl[0].length - 1));
  const variants = {};
  for (const entry of splitTop(body, ",")) {
    const { rest, args } = withAttrs(entry, "a variant of Action");
    const parsed = rest.match(/^([A-Z]\w*)\s*([\s\S]*)$/);
    if (!parsed) throw new Error(`${ACTIONS}: can't read the variant \`${rest}\``);
    const name = argValue(args, "rename") ?? pascalToCamel(parsed[1]);
    const shape = parsed[2];
    if (shape === "") variants[name] = { fields: [] };
    else if (shape.startsWith("(") && shape.endsWith(")")) variants[name] = { newtype: shape.slice(1, -1).trim() };
    else if (shape.startsWith("{") && shape.endsWith("}")) {
      variants[name] = {
        fields: splitTop(shape.slice(1, -1), ",").map((fieldEntry) => {
          const field = withAttrs(fieldEntry, `${parsed[1]}`);
          const named = field.rest.match(/^([a-z_][a-z0-9_]*)\s*:\s*([\s\S]+)$/);
          if (!named) throw new Error(`${ACTIONS}: can't read \`${field.rest}\` in ${parsed[1]}`);
          return {
            name: argValue(field.args, "rename") ?? snakeToCamel(named[1]),
            type: named[2].replace(/\s+/g, " ").trim(),
            hasDefault: hasArg(field.args, "default"),
          };
        }),
      };
    } else throw new Error(`${ACTIONS}: can't read the variant \`${rest}\``);
  }
  return variants;
}

/** `ROUTES` in the daemon: `[[path, action], …]`. */
function parseDaemonRoutes(text) {
  const table = text.match(/const ROUTES:[^=]*=\s*&\[([\s\S]*?)\];/);
  if (!table) throw new Error(`${DAEMON}: no \`const ROUTES\` table`);
  const rows = [...stripComments(table[1]).matchAll(/\(\s*"([^"]+)"\s*,\s*"([^"]+)"\s*\)/g)].map((m) => [m[1], m[2]]);
  if (rows.length === 0) throw new Error(`${DAEMON}: ROUTES has no rows this check can read`);
  return rows;
}

/** `RouteBodies` in the Steam Deck panel: `{ path: body type }`. */
function parseDeckRoutes(text) {
  const decl = text.match(/export interface RouteBodies\s*\{/);
  if (!decl) throw new Error(`${DECK_ROUTES}: no \`export interface RouteBodies\``);
  const routes = {};
  for (const member of splitTop(bracketed(text, decl.index + decl[0].length - 1), ";")) {
    const parsed = member.match(/^"([^"]+)"\s*:\s*([\s\S]+)$/);
    if (!parsed) throw new Error(`${DECK_ROUTES}: can't read \`${member}\` in RouteBodies`);
    if (routes[parsed[1]]) throw new Error(`${DECK_ROUTES}: RouteBodies lists "${parsed[1]}" twice`);
    routes[parsed[1]] = parsed[2].replace(/\s+/g, " ").trim();
  }
  return routes;
}

const errors = [];

// Two items of one name would have the later one checked under the earlier one's interface.
const rust = {};
const models = {};
for (const file of RUST_FILES) {
  for (const item of parseRust(file)) {
    const earlier = rust[item.name];
    if (!earlier) {
      rust[item.name] = item;
      if (file === MODELS) models[item.name] = item;
    } else if (earlier.serde || item.serde) {
      errors.push(
        `${item.name}: declared in both ${earlier.file} and ${item.file}. types.ts can name only one; rename the other.`
      );
    }
  }
}
const { interfaces, unions, actions } = parseTypes();

/** Why the TypeScript type `ts` can't carry the Rust type `rs`, or null. Null-ness is checked apart. */
function typeMismatch(rs, ts) {
  rs = rs.trim().replace(/^Option<([\s\S]+)>$/, "$1").trim();
  const parts = splitTop(ts, "|").filter((part) => part !== "null");
  const bare = parts.length === 1 && parts[0].startsWith("(") && parts[0].endsWith(")") ? parts[0].slice(1, -1).trim() : null;
  if (bare !== null) return typeMismatch(rs, bare);
  const tsType = parts.join(" | ");
  const differs = `\`${rs}\` in Rust, but \`${tsType}\` in TypeScript`;

  if (NUMBERS.has(rs)) return tsType === "number" ? null : differs;
  if (rs === "String" || rs === "&str" || rs === "&'static str") return tsType === "string" ? null : differs;
  if (rs === "bool") return tsType === "boolean" ? null : differs;

  const list = rs.match(/^Vec<([\s\S]+)>$/);
  if (list) {
    const element = tsType.match(/^([\s\S]+)\[\]$/)?.[1] ?? tsType.match(/^(?:Readonly)?Array<([\s\S]+)>$/)?.[1];
    return element ? typeMismatch(list[1], element) : `${differs}, which isn't an array`;
  }
  const map = rs.match(/^(?:HashMap|BTreeMap)<([\s\S]+)>$/);
  if (map) {
    // Whatever the key is in Rust, JSON writes it as a string.
    const value = tsType.match(/^Record<string,\s*([\s\S]+)>$/)?.[1];
    return value ? typeMismatch(splitTop(map[1], ",")[1], value) : `${differs}, which isn't a Record<string, …>`;
  }

  if (!/^\w+$/.test(rs)) return `\`${rs}\` is a Rust type this check doesn't know`;
  const named = SAME_AS[rs] ?? rs;
  if (tsType === named) {
    return interfaces[named] || unions[named] ? null : `types.ts has no interface or string union named ${named}`;
  }
  if (UNTYPED[rs]) {
    return tsType === "unknown" || tsType === "Record<string, unknown>" ? null : differs;
  }
  const item = rust[rs];
  if (item?.kind === "enum" && item.serialized) {
    if (tsType === "string") return LOOSE_ENUMS[rs] ? null : `${differs}; name its variants, or list it in LOOSE_ENUMS`;
    if (parts.every((part) => /^"[^"]*"$/.test(part))) {
      const written = parts.map((part) => part.slice(1, -1));
      const variants = item.members.map((member) => member.name);
      const missing = variants.filter((variant) => !written.includes(variant));
      const extra = written.filter((value) => !variants.includes(value));
      if (missing.length) return `the union is missing ${rs}'s ${missing.map((v) => `"${v}"`).join(", ")}`;
      if (extra.length) return `${extra.map((v) => `"${v}"`).join(", ")} ${extra.length > 1 ? "are" : "is"} not in ${rs}`;
      return null;
    }
  }
  return differs;
}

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
    const mismatch = ts && typeMismatch(field.type, ts.type);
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
    } else if (mismatch) {
      errors.push(`${where}: ${mismatch}.`);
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
for (const name of Object.keys(LOOSE_ENUMS)) {
  if (rust[name]?.kind !== "enum") errors.push(`${name}: listed in LOOSE_ENUMS in check-types.mjs but not a Rust enum. Remove it.`);
}
for (const [name, other] of Object.entries(SAME_AS)) {
  const shape = (struct) =>
    struct?.kind === "struct" && struct.serialized
      ? serializedFields(rust, struct).map((field) => `${field.name}: ${field.type}`).sort().join("; ")
      : null;
  if (shape(rust[name]) === null || shape(rust[name]) !== shape(rust[other])) {
    errors.push(`${name}: SAME_AS in check-types.mjs types it as ${other}, but the two Rust structs don't serialize the same fields.`);
  }
}

// The request side: the `Action` union against the enum the daemon decodes.
const variants = parseActionEnum();
for (const [name, variant] of Object.entries(variants)) {
  const where = `Action "${name}"`;
  const ts = actions[name];
  if (!ts) {
    errors.push(`${where}: a variant in ${ACTIONS}, but the Action union in types.ts doesn't list it.`);
    continue;
  }
  if (variant.newtype) {
    // serde puts a newtype variant's own fields next to the tag, which an intersection says.
    const inner = SAME_AS[variant.newtype] ?? variant.newtype;
    if (ts.fields.length > 0 || ts.intersects.length !== 1 || ts.intersects[0] !== inner) {
      errors.push(`${where}: carries a ${variant.newtype} in Rust, so types.ts must write it \`{ type: "${name}" } & ${inner}\`.`);
    } else if (!interfaces[inner]) {
      errors.push(`${where}: types.ts has no interface named ${inner}.`);
    }
    continue;
  }
  if (ts.intersects.length > 0) {
    errors.push(`${where}: intersects ${ts.intersects.join(" & ")} in types.ts, but the Rust variant names its fields itself.`);
  }
  for (const field of variant.fields) {
    const declared = ts.fields.find((f) => f.name === field.name);
    const at = `${where}.${field.name}`;
    const optional = field.type.startsWith("Option<");
    const mismatch = declared && typeMismatch(field.type, declared.type);
    if (!declared) {
      errors.push(`${at}: a field in ${ACTIONS}, but types.ts doesn't declare it.`);
    } else if (optional && !declared.nullable) {
      errors.push(`${at}: an Option in Rust, so types.ts must allow null.`);
    } else if (!optional && declared.nullable) {
      errors.push(`${at}: allows null in types.ts, but isn't an Option in Rust, which would refuse it.`);
    } else if (declared.optional && !optional && !field.hasDefault) {
      errors.push(`${at}: optional (?) in types.ts, but Rust has no #[serde(default)] for it and would refuse an action without it.`);
    } else if (mismatch) {
      errors.push(`${at}: ${mismatch}.`);
    }
  }
  for (const field of ts.fields) {
    if (!variant.fields.some((f) => f.name === field.name)) {
      errors.push(`${where}.${field.name}: declared in types.ts, but the variant in ${ACTIONS} has no such field.`);
    }
  }
}
for (const name of Object.keys(actions)) {
  if (!variants[name]) errors.push(`Action "${name}": listed in types.ts, but not a variant in ${ACTIONS}.`);
}

// Where the Steam Deck panel posts: its route map against the daemon's table.
const daemon = read(DAEMON);
const daemonRoutes = parseDaemonRoutes(daemon);
const deckSource = stripComments(read(DECK_ROUTES));
const deckRoutes = parseDeckRoutes(deckSource);
if (!/type Body<K extends Action\["type"\]> = Omit<ActionFields<K>, "displayId">;/.test(deckSource)) {
  errors.push(`${DECK_ROUTES}: \`Body<K>\` must be \`Omit<ActionFields<K>, "displayId">\`, which is what this check assumes a route's body is.`);
}
for (const [path, action] of daemonRoutes) {
  const where = `Route ${path}`;
  const variant = variants[action];
  if (!variant) {
    errors.push(`${where}: ${DAEMON} decodes it into "${action}", which is not a variant in ${ACTIONS}.`);
    continue;
  }
  // The daemon fills `displayId` in from the path, and from nowhere else.
  const takesDisplay = Boolean(variant.fields?.some((field) => field.name === "displayId"));
  if (takesDisplay !== path.includes("/:id/")) {
    errors.push(`${where}: "${action}" ${takesDisplay ? "needs a displayId, so the path needs an `:id`" : "has no displayId, so the path must not have an `:id`"}.`);
  }
  const body = deckRoutes[path];
  if (!body) {
    errors.push(`${where}: in ROUTES in ${DAEMON}, but RouteBodies in ${DECK_ROUTES} doesn't list it.`);
  } else if (body !== `Body<"${action}">`) {
    errors.push(`${where}: the daemon decodes it into "${action}", but RouteBodies types its body as \`${body}\`; it must be \`Body<"${action}">\`.`);
  }
}
for (const [path, body] of Object.entries(deckRoutes)) {
  if (daemonRoutes.some(([known]) => known === path)) continue;
  const action = BODYLESS_ROUTES[path];
  if (!action) {
    errors.push(`Route ${path}: in RouteBodies in ${DECK_ROUTES}, but not in ROUTES in ${DAEMON}.`);
  } else if (!daemon.includes(`.route("${path}"`)) {
    errors.push(`Route ${path}: listed in BODYLESS_ROUTES in check-types.mjs, but ${DAEMON} no longer registers it.`);
  } else if (variants[action]?.fields?.length !== 0) {
    errors.push(`Route ${path}: takes no body, but "${action}" in ${ACTIONS} isn't a variant without fields.`);
  } else if (body !== "Record<string, never>") {
    errors.push(`Route ${path}: takes no body, so RouteBodies must type it \`Record<string, never>\`, not \`${body}\`.`);
  }
}

if (errors.length) {
  console.error(`The shared TypeScript doesn't match the Rust it mirrors (${errors.length}):\n`);
  for (const error of errors) console.error(`  - ${error}`);
  process.exit(1);
}
console.log(
  `types.ts matches the Rust models: ${Object.keys(interfaces).length} interfaces, ${Object.keys(unions).filter((name) => rust[name]).length} enums, ` +
    `${Object.keys(variants).length} actions, ${Object.keys(deckRoutes).length} Steam Deck routes.`
);
