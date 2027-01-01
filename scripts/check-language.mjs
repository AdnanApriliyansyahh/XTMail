// Memeriksa bahwa semua teks aplikasi punya terjemahan Inggris, tanpa isian yang hilang dan
// tanpa terjemahan yang tidak terpakai. Dijalankan oleh `npm test`.
import { readFileSync, readdirSync } from "node:fs";
import { parse } from "acorn";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const problems = [];
const names = (text) => [...new Set([...text.matchAll(/(?<!\{)\{(\w+)(?:\|[^|{}]*\|[^{}]*)?\}(?!\})/g)].map((m) => m[1]))].sort().join();

function check(where, texts, used) {
  for (const [source, english] of texts) {
    if (!used.has(source)) problems.push(`${where}: tidak terpakai: ${source}`);
    if (names(source) !== names(english)) problems.push(`${where}: isiannya berbeda: ${source}`);
  }
  for (const [source, place] of used) if (!texts.has(source)) problems.push(`${place}: belum diterjemahkan: ${source}`);
}

// Tampilan
const { EN } = await import(`data:text/javascript,${encodeURIComponent(read("ui/js/en.js"))}`);
const inUi = new Map();
/** Kata yang sama di kedua bahasa. */
const SAME = new Set(["XTMail", "Email", "Folder", "Ctrl+K"]);

for (const file of readdirSync(new URL("../ui/js", import.meta.url)).filter((f) => !["en.js", "i18n.js", "icons.js"].includes(f))) {
  const source = read(`ui/js/${file}`);
  const note = (node, key) => { if (!inUi.has(key)) inUi.set(key, `${file}:${source.slice(0, node.start).split("\n").length}`); };
  const walk = (node, parent) => {
    if (node.type === "TaggedTemplateExpression" && node.tag.name === "tr") {
      note(node, node.quasi.quasis.map((q, i) => (i ? `{${i - 1}}` : "") + q.value.cooked).join(""));
      node.quasi.expressions.forEach((e) => walk(e, node));
      return;
    }
    if (node.type === "CallExpression" && node.callee.name === "tr") {
      const [text, context] = node.arguments;
      // `tr(x)` untuk teks yang baru diketahui saat berjalan tidak bisa diperiksa di sini.
      if (text.type === "Literal") note(node, context ? `${text.value}@${context.value}` : text.value);
      else problems.push(`${file}: tr() butuh teks langsung`);
      return;
    }
    const plain = node.type === "Literal" && typeof node.value === "string" && node.value;
    if (plain && /^\p{Lu}| /u.test(plain) && Object.hasOwn(EN, plain) && !(parent.type === "Property" && parent.key === node)) {
      problems.push(`${file}: lupa memakai tr(): ${plain}`);
    }
    for (const value of Object.values(node)) for (const child of [value].flat()) if (child?.type) walk(child, node);
  };
  walk(parse(source, { ecmaVersion: "latest", sourceType: "module" }), {});
}
const body = read("ui/index.html").split("<body>")[1];
for (const [, attribute, text] of body.matchAll(/(?:title|aria-label|placeholder)="([^"]+)"|>([^<>]+)</g)) {
  const key = (attribute ?? text).trim();
  if (/\p{L}/u.test(key) && !SAME.has(key)) inUi.set(key, "index.html");
}
check("en.js", new Map(Object.entries(EN)), inUi);

// Rust
const STRING = String.raw`"((?:[^"\\]|\\[\s\S])*)"`;
const literal = (text) => JSON.parse(`"${text.replace(/\\\r?\n\s*/g, "")}"`);
const inRust = new Map();
for (const folder of ["crates/core/src", "src-tauri/src"]) {
  for (const file of readdirSync(new URL(`../${folder}`, import.meta.url)).filter((f) => f.endsWith(".rs") && !["en.rs", "lang.rs"].includes(f))) {
    for (const [, text] of read(`${folder}/${file}`).matchAll(new RegExp(String.raw`(?<!\w)t!\(\s*${STRING}`, "g"))) inRust.set(literal(text), file);
  }
}
// Nama variabel kampanye diterjemahkan lewat `lang::text`.
for (const name of ["nama", "email", "perusahaan", "jabatan", "telepon"]) inRust.set(name, "campaigns.rs");
const pairs = [...read("crates/core/src/en.rs").matchAll(new RegExp(String.raw`\(${STRING}, ${STRING}\),`, "g"))].map(([, a, b]) => [literal(a), literal(b)]);
check("en.rs", new Map(pairs), inRust);

if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`Terjemahan lengkap: ${inUi.size} teks tampilan, ${inRust.size} teks Rust.`);
