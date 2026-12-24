import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import * as clipboardModule from "./clipboard.mjs";

const { createClipboardSession, crc32Ieee, implementation, sanitizeHtml, sanitizePng } = clipboardModule;
const SOURCE_PATH = new URL("./clipboard.mjs", import.meta.url);
const VECTORS = JSON.parse(readFileSync(new URL("../vectors/sanitize.json", import.meta.url), "utf8"));
const SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const GRANTED = { grants: "clipboard.read\nclipboard.write", userActivation: true, foreground: true };

// A Blob's media type without the parameters some runtimes append (`;charset=utf-8`).
const mediaType = (blob) => blob.type.split(";")[0];
const hex = (text) => Uint8Array.from(text.match(/../g) ?? [], (h) => parseInt(h, 16));

function concat(parts) {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.byteLength, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.byteLength;
  }
  return out;
}

/** A vector's chunk bytes, built with this side's CRC. */
function vectorChunk([kind, dataHex, flag]) {
  const data = hex(dataHex);
  const chunk = new Uint8Array(12 + data.byteLength);
  const view = new DataView(chunk.buffer);
  view.setUint32(0, data.byteLength, false);
  chunk.set(new TextEncoder().encode(kind), 4);
  chunk.set(data, 8);
  const crc = crc32Ieee(chunk.subarray(4, 8 + data.byteLength));
  view.setUint32(8 + data.byteLength, flag === "bad-crc" ? (crc ^ 1) >>> 0 : crc, false);
  return chunk;
}

function vectorPng(v) {
  const bytes = concat([
    v.signature ? hex(v.signature) : Uint8Array.from(SIGNATURE),
    ...v.chunks.map(vectorChunk),
    hex(v.trailing ?? ""),
  ]);
  return bytes.subarray(0, bytes.byteLength - (v.truncate ?? 0));
}

function vectorExpected(v) {
  if (v.error) return { error: v.error };
  return { bytes: concat([Uint8Array.from(SIGNATURE), ...v.kept.map((i) => vectorChunk(v.chunks[i]))]) };
}

/** Every vector `mod`'s sanitizers disagree with, by name. */
function vectorMismatches(vectors, mod) {
  const mismatches = [];
  for (const v of vectors.html) {
    const got = mod.sanitizeHtml(v.input);
    if (got !== v.output) mismatches.push(`html ${v.name}: got ${JSON.stringify(got)}`);
  }
  for (const v of vectors.png) {
    let got;
    try {
      got = { bytes: mod.sanitizePng(vectorPng(v)) };
    } catch (err) {
      got = { error: err.code };
    }
    const want = vectorExpected(v);
    const same = want.error ? got.error === want.error : got.bytes && Buffer.from(got.bytes).equals(Buffer.from(want.bytes));
    if (!same) mismatches.push(`png ${v.name}: got ${got.error ?? got.bytes.byteLength}`);
  }
  return mismatches;
}

/** A fake async clipboard recording every touch, and a recording `ClipboardItem`. */
function makeClipboard() {
  const touches = [];
  let text = null;
  const items = [];
  const clipboard = {
    async readText() {
      touches.push("readText");
      return text;
    },
    async writeText(value) {
      touches.push("writeText");
      text = value;
    },
    async write(list) {
      touches.push("write");
      items.push(...list);
    },
    async writeHtml() {
      touches.push("writeHtml");
    },
  };
  class ClipboardItem {
    constructor(entries) {
      this.entries = entries;
      this.promisedAtConstruction = Object.values(entries).every((v) => v instanceof Promise);
    }
  }
  return { clipboard, ClipboardItem, touches, items };
}

/** Imports the module with each `[anchor, replacement]` applied, each anchor matching exactly once. */
async function mutated(name, edits) {
  let source = readFileSync(SOURCE_PATH, "utf8");
  for (const [anchor, replacement] of edits) {
    expect(source.split(anchor).length - 1).toBe(1);
    source = source.replace(anchor, replacement);
  }
  const tag = `\n// seed: ${name}\n`;
  const url = URL.createObjectURL(new Blob([source, tag], { type: "text/javascript" }));
  try {
    return await import(url);
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** Clipboard touches a session makes when every call omits its call context. */
async function touchesWithoutContext(mod) {
  const fake = makeClipboard();
  const session = mod.createClipboardSession(fake);
  const png = vectorPng(VECTORS.png[0]);
  for (const call of [() => session.readText(), () => session.writeText("t"), () => session.writeHtml("<b>h</b>"), () => session.writePng(png)]) {
    await call().catch(() => {});
  }
  return fake.touches.length;
}

/** Whether `writeHtml` goes through `clipboard.write` with a Promise<Blob> built at construction. */
async function htmlUsesClipboardItem(mod) {
  const fake = makeClipboard();
  const session = mod.createClipboardSession(fake);
  const pending = session.writeHtml('<p onclick="x()"><ruby>日<rt>ひ</rt></ruby><script>evil()</script></p>', GRANTED);
  const [item] = fake.items;
  const clean = await pending;
  if (fake.touches.join() !== "write" || fake.items.length !== 1 || !item?.promisedAtConstruction) return false;
  const html = await item.entries["text/html"];
  const plain = await item.entries["text/plain"];
  if (!html || !plain || Object.keys(item.entries).length !== 2) return false;
  return clean === "<p><ruby>日<rt>ひ</rt></ruby></p>" && mediaType(html) === "text/html" && (await html.text()) === clean
    && mediaType(plain) === "text/plain" && (await plain.text()) === "日";
}

describe("@exact/clipboard web sanitizers", () => {
  test("answer every shared vector exactly as the Rust sanitizer does", () => {
    expect(crc32Ieee(new TextEncoder().encode("123456789"))).toBe(0xcbf43926);
    expect(VECTORS.html.length).toBeGreaterThanOrEqual(30);
    expect(VECTORS.png.length).toBeGreaterThanOrEqual(13);
    expect(vectorMismatches(VECTORS, clipboardModule)).toEqual([]);
  });

  test("seeded: a wrong expectation is refused by the comparison", () => {
    const vectors = structuredClone(VECTORS);
    vectors.html[1].output = vectors.html[1].input;
    vectors.png[0].kept = [0, 1, 2, 3, 4, 5, 6, 7];
    const mismatches = vectorMismatches(vectors, clipboardModule);
    expect(mismatches.length).toBe(2);
    expect(mismatches[0]).toContain("single-quoted javascript href");
    expect(mismatches[1]).toContain("keeps image and APNG chunks");
  });

  test("seeded: a regex blocklist sanitizer fails the shared vectors", async () => {
    const blocklist = await mutated("blocklist", [[
      "export function sanitizeHtml(raw, maxBytes = MAX_CLIPBOARD_BYTES) {",
      "export function sanitizeHtml(raw) { return String(raw).replace(/<script\\b[^>]*>[\\s\\S]*?<\\/script>/gi, '').replace(/\\s+on[a-z]+\\s*=\\s*(\"[^\"]*\"|'[^']*'|[^\\s>]+)/gi, ''); }\nexport function unusedSanitizeHtml(raw, maxBytes = MAX_CLIPBOARD_BYTES) {",
    ]]);
    const mismatches = vectorMismatches(VECTORS, blocklist);
    expect(mismatches.some((m) => m.includes("single-quoted javascript href"))).toBe(true);
    expect(mismatches.some((m) => m.includes("split script tag"))).toBe(true);
  });

  test("refuses HTML and PNG over the cap", () => {
    expect(() => sanitizeHtml("<p>1234567890</p>", 5)).toThrow("exceeds 5 byte cap");
    expect(() => sanitizePng(vectorPng(VECTORS.png[0]), 10)).toThrow("exceeds 10 byte cap");
  });
});

describe("@exact/clipboard web session", () => {
  test("touches nothing without an explicit call context", async () => {
    expect(await touchesWithoutContext(clipboardModule)).toBe(0);
    const fake = makeClipboard();
    const session = createClipboardSession(fake);
    await expect(session.readText()).rejects.toMatchObject({ code: "GRANT_DENIED" });
    await expect(session.readText({ grants: "clipboard.read" })).rejects.toMatchObject({ code: "USER_ACTIVATION_REQUIRED" });
    await expect(session.readText({ grants: ["clipboard.read"], userActivation: true })).rejects.toMatchObject({ code: "FOREGROUND_REQUIRED" });
    await expect(session.writeText("x", { grants: "clipboard.read", foreground: true })).rejects.toMatchObject({ code: "GRANT_DENIED" });
    expect(fake.touches).toEqual([]);
  });

  test("seeded: a context defaulting to granted touches the clipboard and is refused", async () => {
    const seeded = await mutated("default-context", [[
      "const call = context ?? {};",
      'const call = context ?? { grants: "clipboard.read\\nclipboard.write", userActivation: true, foreground: true };',
    ]]);
    expect(await touchesWithoutContext(seeded)).toBe(4);
  });

  test("writes HTML through clipboard.write with a Promise<Blob> ClipboardItem", async () => {
    expect(await htmlUsesClipboardItem(clipboardModule)).toBe(true);
  });

  test("HTML carries the same plain text as the Apple clipboard", async () => {
    const fake = makeClipboard();
    const session = createClipboardSession(fake);
    const cases = VECTORS.html.filter((v) => v.plain !== undefined);
    expect(cases.length).toBeGreaterThanOrEqual(7);
    for (const { input, plain } of cases) {
      await session.writeHtml(input, GRANTED);
      const blob = await fake.items.pop().entries["text/plain"];
      expect(await blob.text()).toBe(plain);
    }
  });

  test("seeded: the non-standard writeHtml branch is refused", async () => {
    const seeded = await mutated("write-html", [[
      'await writeItem(clipboard, "writeHtml",',
      'if (typeof clipboard?.writeHtml === "function") await clipboard.writeHtml(clean); else await writeItem(clipboard, "writeHtml",',
    ]]);
    expect(await htmlUsesClipboardItem(seeded)).toBe(false);
  });

  test("seeded: keeping the reading in plain text fails the clipboard item check", async () => {
    const seeded = await mutated("ruby-reading", [["if (annotationDepth) continue;", ""]]);
    expect(await htmlUsesClipboardItem(seeded)).toBe(false);
  });

  test("seeded: an HTML-only clipboard item fails the plain-text check", async () => {
    const seeded = await mutated("no-plain", [[', "text/plain": plainText(clean)', ""]]);
    expect(await htmlUsesClipboardItem(seeded)).toBe(false);
  });

  test("writes a sanitized PNG as an image/png item and refuses an invalid one", async () => {
    const fake = makeClipboard();
    const session = createClipboardSession(fake);
    const v = VECTORS.png[0];
    await session.writePng(vectorPng(v), GRANTED);
    const blob = await fake.items[0].entries["image/png"];
    expect(mediaType(blob)).toBe("image/png");
    expect(Buffer.from(await blob.arrayBuffer()).equals(Buffer.from(vectorExpected(v).bytes))).toBe(true);
    await expect(session.writePng(vectorPng(VECTORS.png[3]), GRANTED)).rejects.toMatchObject({ code: "INVALID_PNG", message: "MISSING_IHDR" });
    await expect(session.writePng("not bytes", GRANTED)).rejects.toMatchObject({ code: "INVALID_ARGUMENT" });
    expect(fake.touches).toEqual(["write"]);
  });

  test("enforces the payload cap on reads and writes, isolates sessions, and refuses after destroy", async () => {
    const a = makeClipboard();
    const b = makeClipboard();
    const sA = createClipboardSession({ ...a, maxBytes: 16 });
    const sB = createClipboardSession({ ...b, maxBytes: 64 });
    await expect(sA.writeText("01234567890123456789", GRANTED)).rejects.toMatchObject({ code: "PAYLOAD_TOO_LARGE" });
    await sB.writeText("01234567890123456789", GRANTED);
    await a.clipboard.writeText("01234567890123456789");
    await expect(sA.readText(GRANTED)).rejects.toMatchObject({ code: "PAYLOAD_TOO_LARGE" });
    await sA.writeText("alpha", GRANTED);
    expect(await sA.readText(GRANTED)).toEqual({ text: "alpha" });
    sA.destroy();
    await expect(sA.readText(GRANTED)).rejects.toMatchObject({ code: "SESSION_DESTROYED" });
    expect(await sB.readText(GRANTED)).toEqual({ text: "01234567890123456789" });
    expect(Object.keys(sB).filter((k) => k.endsWith("ForTest"))).toEqual([]);
  });
});

describe("@exact/clipboard web implementation", () => {
  test("an empty clipboard reads as no text", async () => {
    const fake = makeClipboard();
    const session = createClipboardSession(fake);
    // `navigator.clipboard.readText()` answers "" when the clipboard holds no text.
    await fake.clipboard.writeText("");
    expect(await session.readText(GRANTED)).toEqual({ text: null });
    await fake.clipboard.writeText(" ");
    expect(await session.readText(GRANTED)).toEqual({ text: " " });
  });

  test("derives the call context from grants, foreground and user activation", async () => {
    const fake = makeClipboard();
    let shown = true;
    const host = {
      navigator: { clipboard: fake.clipboard, userActivation: { isActive: true } },
      ClipboardItem: fake.ClipboardItem,
      Blob,
    };
    const impl = implementation({ grants: "clipboard.read\nclipboard.write", foreground: () => shown }, host);
    expect(await impl.writeText({ text: "hi" }, { origin: "app" })).toBe(null);
    expect(await impl.readText({}, { origin: "app" })).toEqual({ text: "hi" });
    expect(await impl.writeHtml({ html: "<b onclick=x>b</b>" })).toBe("<b>b</b>");
    host.navigator.userActivation.isActive = false;
    expect(await impl.readText({})).toEqual({ error: "USER_ACTIVATION_REQUIRED" });
    shown = false;
    expect(await impl.writeText({ text: "bg" })).toEqual({ error: "FOREGROUND_REQUIRED" });
    const ungranted = implementation({ grants: "", foreground: () => true }, host);
    expect(await ungranted.writeText({ text: "no" })).toEqual({ error: "GRANT_DENIED" });
    impl.destroy();
    expect(await impl.writeText({ text: "late" })).toEqual({ error: "SESSION_DESTROYED" });
    expect(fake.touches).toEqual(["writeText", "readText", "write"]);
  });

  test("a browser's refusal answers a string code, never its numeric legacy code", async () => {
    const refusing = (name) => {
      const refuse = async () => {
        throw new DOMException("refused", name);
      };
      const clipboard = { readText: refuse, writeText: refuse, write: refuse };
      const host = { navigator: { clipboard, userActivation: { isActive: true } }, ClipboardItem: makeClipboard().ClipboardItem, Blob };
      return implementation({ grants: "clipboard.read\nclipboard.write", foreground: () => true }, host);
    };
    expect(new DOMException("", "NotAllowedError").code).toBe(0);
    const denied = refusing("NotAllowedError");
    expect(await denied.readText()).toEqual({ error: "PERMISSION_DENIED" });
    expect(await denied.writeText({ text: "x" })).toEqual({ error: "PERMISSION_DENIED" });
    expect(await denied.writeHtml({ html: "<b>x</b>" })).toEqual({ error: "PERMISSION_DENIED" });
    expect(await refusing("DataError").readText()).toEqual({ error: "UNAVAILABLE" });
  });

  test("runs on the real globals and refuses without throwing", async () => {
    const impl = implementation({ grants: "clipboard.read\nclipboard.write", foreground: () => true });
    const answers = await Promise.all([impl.readText({}), impl.writeText({ text: "x" }), impl.writeHtml({ html: "<b>x</b>" })]);
    for (const answer of answers) expect(typeof answer?.error).toBe("string");
    const background = implementation({ grants: "clipboard.write", foreground: () => false });
    expect(await background.writeText({ text: "x" })).toEqual({ error: "FOREGROUND_REQUIRED" });
  });
});

/**
 * Reads of `navigator.clipboard` through `implementation`: refused calls (no grant,
 * background, no activation) first, then one admitted write. The getter throws, so a
 * read during construction or a refusal fails the call; an admitted call reads it once.
 */
async function clipboardReadsThroughImplementation(mod) {
  const fake = makeClipboard();
  let reads = 0;
  let admitting = false;
  const navigator = { userActivation: { isActive: false } };
  Object.defineProperty(navigator, "clipboard", {
    get() {
      reads += 1;
      if (!admitting) throw new Error("navigator.clipboard read before admission");
      return fake.clipboard;
    },
  });
  const host = { navigator, ClipboardItem: fake.ClipboardItem, Blob };
  let shown = true;
  const refusals = [];
  const ungranted = mod.implementation({ grants: "", foreground: () => shown }, host);
  refusals.push(await ungranted.writeText({ text: "no" }));
  const impl = mod.implementation({ grants: "clipboard.read\nclipboard.write", foreground: () => shown }, host);
  refusals.push(await impl.readText({}));
  shown = false;
  refusals.push(await impl.writeText({ text: "bg" }));
  const readsWhileRefused = reads;
  shown = true;
  admitting = true;
  const admitted = await impl.writeText({ text: "yes" });
  return { refusals, readsWhileRefused, admitted, reads, touches: fake.touches };
}

const METADATA_VECTOR = VECTORS.png.find((v) => v.name === "keeps image and APNG chunks, strips metadata");
const POLICY_HTML_PROBE = "<b>x</b><script>evil()</script>";

/** What a later session's sanitizers answer: the HTML probe and the metadata-stripping PNG vector. */
function policyAnswers(mod) {
  let png;
  try {
    png = Buffer.from(mod.sanitizePng(vectorPng(METADATA_VECTOR))).toString("hex");
  } catch (err) {
    png = `error ${err.code}`;
  }
  return `${mod.sanitizeHtml(POLICY_HTML_PROBE)}|${png}`;
}

/** Widens a set or list export with metadata chunk types and a dropped tag. */
function widen(value) {
  for (const name of ["tEXt", "iTXt", "zTXt", "eXIf", "script"]) {
    if (typeof value.add === "function") value.add(name);
    else if (Array.isArray(value)) value.push(name);
  }
}

function clear(value) {
  if (typeof value.clear === "function") value.clear();
  else if (Array.isArray(value)) value.length = 0;
}

/** Exports whose widening or clearing changes what a later session's sanitizers answer. */
async function mutablePolicyExports(mod) {
  const before = policyAnswers(mod);
  const widened = [];
  for (const [name, value] of Object.entries(mod)) {
    if (value === null || typeof value !== "object") continue;
    for (const mutate of [widen, clear]) {
      try {
        mutate(value);
      } catch {
        continue;
      }
      if (policyAnswers(mod) !== before) {
        widened.push(name);
        break;
      }
    }
  }
  return widened;
}

/** True when `mod`'s PNG sanitizer keeps the metadata vector's `tEXt` or `eXIf` chunk. */
function keepsPngMetadata(mod) {
  const kept = Buffer.from(mod.sanitizePng(vectorPng(METADATA_VECTOR))).toString("latin1");
  return kept.includes("tEXt") || kept.includes("eXIf");
}

describe("@exact/clipboard web policy and clipboard reads", () => {
  test("navigator.clipboard is read only after a call is admitted", async () => {
    const got = await clipboardReadsThroughImplementation(clipboardModule);
    expect(got.refusals).toEqual([
      { error: "GRANT_DENIED" },
      { error: "USER_ACTIVATION_REQUIRED" },
      { error: "FOREGROUND_REQUIRED" },
    ]);
    expect(got.readsWhileRefused).toBe(0);
    expect(got.admitted).toBe(null);
    expect(got.reads).toBe(1);
    expect(got.touches).toEqual(["writeText"]);
  });

  test("seeded: reading navigator.clipboard while constructing the session is refused", async () => {
    const seeded = await mutated("eager-clipboard", [[
      "get clipboard() {\n      return host.navigator?.clipboard ?? null;\n    },",
      "clipboard: host.navigator?.clipboard ?? null,",
    ]]);
    await expect(clipboardReadsThroughImplementation(seeded)).rejects.toThrow("read before admission");
  });

  test("no export can widen the sanitizer policy of later sessions", async () => {
    expect(await mutablePolicyExports(clipboardModule)).toEqual([]);
    expect(clipboardModule.sanitizeHtml(POLICY_HTML_PROBE)).toBe("<b>x</b>");
    for (const name of ["ALLOWED_PNG_CHUNKS", "ALLOWED_TAGS", "DROP_BODY_TAGS"]) {
      expect(name in clipboardModule).toBe(false);
    }
    expect(keepsPngMetadata(clipboardModule)).toBe(false);
    expect(vectorMismatches({ html: [], png: [METADATA_VECTOR] }, clipboardModule)).toEqual([]);
  });

  test("seeded: an exported PNG chunk allowlist lets a caller keep tEXt for later sessions", async () => {
    const seeded = await mutated("exported-png-chunks", [
      ["const ALLOWED_PNG_CHUNKS = new Set([", "export const ALLOWED_PNG_CHUNKS = new Set(["],
    ]);
    expect(keepsPngMetadata(seeded)).toBe(false);
    expect(await mutablePolicyExports(seeded)).toEqual(["ALLOWED_PNG_CHUNKS"]);
    expect(keepsPngMetadata(seeded)).toBe(true);
  });

  test("seeded: exported allowlist sets are refused", async () => {
    const seeded = await mutated("exported-policy", [
      ["const ALLOWED_TAGS = new Set([", "export const ALLOWED_TAGS = new Set(["],
      ["const DROP_BODY_TAGS = new Set([", "export const DROP_BODY_TAGS = new Set(["],
    ]);
    expect(await mutablePolicyExports(seeded)).toEqual(["ALLOWED_TAGS", "DROP_BODY_TAGS"]);
  });
});
