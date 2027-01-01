// Checks that the frontend and the Rust side agree on commands and events.
//
// Tauri resolves both by name at run time, so neither compiler notices a
// renamed command, a missing argument or an event that nobody sends. Rust is
// read across all files: a command may move to another module, but its name,
// arguments and registration must not change.

import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const read = (folder, extension) => {
  const root = fileURLToPath(new URL(folder, import.meta.url));
  return readdirSync(root, { recursive: true }).filter(name => name.endsWith(extension))
    .map(name => ({ name, text: readFileSync(`${root}/${name}`, "utf8") }));
};
const camel = name => name.replace(/_(\w)/g, (_, letter) => letter.toUpperCase());

/** Splits on commas outside brackets, so generic types stay whole. */
function splitList(text) {
  const parts = [""];
  let depth = 0;
  for (const character of text) {
    if ("<([{".includes(character)) depth += 1;
    if (">)]}".includes(character)) depth -= 1;
    if (character === "," && depth === 0) parts.push("");
    else parts[parts.length - 1] += character;
  }
  return parts.map(part => part.trim()).filter(Boolean);
}

function balanced(text, open) {
  const pairs = { "(": ")", "{": "}", "[": "]" };
  let depth = 0;
  for (let index = open; index < text.length; index += 1) {
    if (text[index] === text[open]) depth += 1;
    if (text[index] === pairs[text[open]] && --depth === 0) return text.slice(open + 1, index);
  }
  throw new Error("Unbalanced source text");
}

// Rust side ---------------------------------------------------------------
const rust = read("../src-tauri/src", ".rs").map(file => ({ ...file, text: file.text.replace(/^\s*\/\/.*$/gm, "") }));
const commands = new Map();
const structs = new Map();
const rustEmits = new Set();
let registered = [];
for (const { name: file, text } of rust) {
  for (const match of text.matchAll(/#\[tauri::command[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)\s*(?=\()/g)) {
    assert(!commands.has(match[1]), `${match[1]} is defined twice`);
    const parameters = splitList(balanced(text, match.index + match[0].length)).map(parameter => {
      const [name, ...type] = parameter.split(":");
      return { name: camel(name.trim()), type: type.join(":").trim() };
    }).filter(({ type }) => !/^(tauri::)?(AppHandle|State|Window|WebviewWindow|Webview)\b/.test(type));
    commands.set(match[1], { file, parameters });
  }
  for (const match of text.matchAll(/((?:#\[[^\]]*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?struct\s+(\w+)\s*(?=\{)/g)) {
    if (!/Deserialize/.test(match[1])) continue;
    const renamed = /rename_all\s*=\s*"camelCase"/.test(match[1]);
    structs.set(match[2], splitList(balanced(text, match.index + match[0].length)).map(field => {
      const [, name, type] = /(?:pub(?:\([^)]*\))?\s+)?(\w+)\s*:\s*([^:].*)$/s.exec(field.replace(/#\[[^\]]*\]/g, "").trim());
      return { name: renamed ? camel(name) : name, optional: /^Option</.test(type) || /serde\(default/.test(field) };
    }));
  }
  for (const match of text.matchAll(/generate_handler!\s*(?=\[)/g)) {
    registered.push(...splitList(balanced(text, match.index + match[0].length)).map(path => path.split("::").pop()));
  }
  for (const match of text.matchAll(/\.emit(?:_to)?\(\s*(?:"[^"]*"\s*,\s*(?="))?"([^"]+)"/g)) rustEmits.add(match[1]);
}

// Frontend side -----------------------------------------------------------
const calls = [];
const listens = new Set();
const frontendEmits = new Set();
for (const { name: file, text } of read("../src", ".ts")) {
  const source = ts.createSourceFile(file, text, ts.ScriptTarget.ES2022, true);
  const literal = node => node && ts.isStringLiteralLike(node) ? node.text : null;
  const visit = node => {
    if (ts.isCallExpression(node) && ts.isIdentifier(node.expression)) {
      const [first, second] = node.arguments;
      const where = `${file}:${source.getLineAndCharacterOfPosition(node.pos).line + 1}`;
      if (node.expression.text === "invoke") {
        assert(literal(first), `${where}: the command name must be a literal`);
        calls.push({ command: literal(first), argument: second, where });
      }
      if (node.expression.text === "listen") listens.add(literal(first));
      if (node.expression.text === "emit") frontendEmits.add(literal(first));
      if (node.expression.text === "emitTo") frontendEmits.add(literal(second));
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
}

const objectKeys = node => {
  if (!node) return [];
  if (!ts.isObjectLiteralExpression(node) || node.properties.some(ts.isSpreadAssignment)) return null;
  return node.properties.map(property => property.name.text);
};
function checkKeys(where, label, sent, expected) {
  const missing = expected.filter(({ name, optional }) => !optional && !sent.includes(name)).map(({ name }) => name);
  const extra = sent.filter(name => !expected.some(field => field.name === name));
  assert.deepEqual({ missing, extra }, { missing: [], extra: [] }, `${where}: arguments of ${label}`);
}

// Comparison --------------------------------------------------------------
const sorted = values => [...new Set(values)].sort();
assert.equal(new Set(registered).size, registered.length, "A command is registered twice");
assert.deepEqual(sorted(registered), sorted(commands.keys()), "Registered commands and #[tauri::command] functions differ");
assert.deepEqual(sorted(calls.map(call => call.command)), sorted(registered), "Commands used by the frontend and registered commands differ");
let nested = 0;
for (const { command, argument, where } of calls) {
  const { parameters } = commands.get(command);
  const sent = objectKeys(argument);
  assert(sent, `${where}: write the arguments of ${command} as an object literal`);
  checkKeys(where, command, sent, parameters.map(({ name, type }) => ({ name, optional: /^Option</.test(type) })));
  for (const { name, type } of parameters) {
    const property = argument?.properties.find(candidate => candidate.name.text === name);
    const keys = property && ts.isPropertyAssignment(property) ? objectKeys(property.initializer) : null;
    if (!keys || !structs.has(type)) continue; // A typed variable; TypeScript checks its shape.
    checkKeys(where, `${command}.${name}`, keys, structs.get(type));
    nested += 1;
  }
}
// The tray sends the names of its menu entries in one event. Linux has a few more entries.
const trays = rust.filter(({ name }) => /^(linux|native)_tray\.rs$/.test(name));
const names = (text, pattern) => [...text.matchAll(pattern)].map(match => match[1]);
const table = name => read("../src", ".ts").map(({ text }) => new RegExp(`const ${name}\\b[\\s\\S]*?\\n};`).exec(text)?.[0] ?? "").join("");
for (const [sent, handled] of [
  [/\b(?:command|entry)\(\s*(?:app,\s*)?"([\w-]+)"/g, "trayCommands"],
  [/\baction\(\s*"([\w-]+)"/g, "trayRemoteCommands"],
]) {
  const entries = trays.map(({ text }) => names(text, sent));
  assert(entries.length === 2 && entries.every(list => list.length), "The menu entries of a tray were not found");
  assert.deepEqual(sorted(entries.flat()), sorted(names(table(handled), /^  (?:async )?"([\w-]+)"/gm)), "Tray menu entries and their handlers differ");
}
assert.deepEqual(sorted(listens), sorted([...rustEmits, ...frontendEmits]), "Events sent and events listened for differ");

console.log(`IPC contract passed: ${registered.length} commands, ${calls.length} calls, ${nested} request objects, ${listens.size} events.`);
