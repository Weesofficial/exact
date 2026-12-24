// Session-scoped Web adapter for `@exact/clipboard`
// (LLP 1172.008 E2/E3/E7/E12, LLP 1172.008.000 §3.7, LLP 1209.003 D1).
//
// The HTML and PNG sanitizers follow the Rust sanitizer rule for rule
// (`src/sanitize.rs`); both answer `vectors/sanitize.json`. Every call needs an
// explicit call context `{ grants, userActivation, foreground }`, each absent value
// refusing, before `navigator.clipboard` is read. The allowlists are this module's
// own: none is exported, so no caller can widen another session's policy.

export const PACKAGE_ID = "@exact/clipboard";
export const SLICE_NAME = "core";
export const MAX_CLIPBOARD_BYTES = 64 * 1024 * 1024;
export const MAX_DEPTH = 256;

const PNG_SIGNATURE = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const ALLOWED_PNG_CHUNKS = new Set([
  "IHDR", "PLTE", "IDAT", "IEND", "tRNS", "acTL", "fcTL", "fdAT", "sRGB", "gAMA", "pHYs", "cHRM",
]);
const ALLOWED_TAGS = new Set([
  "a", "b", "blockquote", "br", "code", "div", "em", "h1", "h2", "h3", "h4", "h5", "h6", "hr",
  "i", "li", "ol", "p", "pre", "rp", "rt", "ruby", "span", "strong", "table", "tbody", "td", "th",
  "thead", "tr", "u", "ul",
]);
const DROP_BODY_TAGS = new Set([
  "script", "style", "iframe", "object", "svg", "math", "template", "noscript", "textarea",
  "title", "xmp", "noembed", "noframes",
]);
const VOID_TAGS = new Set(["br", "hr"]);
const BLOCK_TAGS = new Set([
  "p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "li", "tr", "blockquote", "pre", "ul", "ol", "table",
]);
const ALLOWED_SCHEMES = ["http://", "https://", "mailto:"];
const NAMED_ENTITIES = [["amp;", "&"], ["lt;", "<"], ["gt;", ">"], ["quot;", '"'], ["apos;", "'"]];
const ESCAPES = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;", "\0": "�" };
const EOF = Symbol("eof");

function makeError(code, message) {
  const err = new Error(message);
  err.code = code;
  return err;
}

const isSpace = (c) => c === 9 || c === 10 || c === 12 || c === 13 || c === 32;
const isAlpha = (c) => (c >= 65 && c <= 90) || (c >= 97 && c <= 122);
const asciiLower = (s) => s.replace(/[A-Z]/g, (ch) => String.fromCharCode(ch.charCodeAt(0) + 32));
const escapeText = (text) => text.replace(/[&<>"'\0]/g, (ch) => ESCAPES[ch]);

function digitValue(c, radix) {
  if (c >= 48 && c <= 57) return c - 48;
  if (radix === 16 && c >= 97 && c <= 102) return c - 87;
  if (radix === 16 && c >= 65 && c <= 70) return c - 55;
  return -1;
}

function entityAt(s, p) {
  for (const [name, ch] of NAMED_ENTITIES) {
    if (s.startsWith(name, p)) return [ch, name.length];
  }
  if (s.charCodeAt(p) !== 35) return null;
  const x = s.charCodeAt(p + 1);
  const hex = x === 120 || x === 88;
  const start = hex ? 2 : 1;
  const radix = hex ? 16 : 10;
  let digits = 0;
  let value = 0;
  for (;;) {
    const d = digitValue(s.charCodeAt(p + start + digits), radix);
    if (d < 0) break;
    value = Math.min(value * radix + d, 0x110000);
    digits += 1;
  }
  if (digits === 0) return null;
  let used = start + digits;
  if (s.charCodeAt(p + used) === 59) used += 1;
  const bad = value === 0 || value > 0x10ffff || (value >= 0xd800 && value <= 0xdfff);
  return [String.fromCodePoint(bad ? 0xfffd : value), used];
}

/** Decodes numeric references (`;` optional) and the five XML entities; any other `&` stays. */
function decodeEntities(raw) {
  let out = "";
  let run = 0;
  let i = 0;
  while (i < raw.length) {
    if (raw.charCodeAt(i) !== 38) {
      i += 1;
      continue;
    }
    const hit = entityAt(raw, i + 1);
    if (!hit) {
      i += 1;
      continue;
    }
    out += raw.slice(run, i) + hit[0];
    i += 1 + hit[1];
    run = i;
  }
  return out + raw.slice(run);
}

function safeHref(raw) {
  const decoded = decodeEntities(raw).replace(/[\u0000-\u001f\u007f]/g, "");
  let a = 0;
  let b = decoded.length;
  while (a < b && decoded.charCodeAt(a) === 32) a += 1;
  while (b > a && decoded.charCodeAt(b - 1) === 32) b -= 1;
  const value = decoded.slice(a, b);
  const lower = asciiLower(value);
  return ALLOWED_SCHEMES.some((scheme) => lower.startsWith(scheme)) ? value : null;
}

function parseTag(s, i) {
  let p = i + 1;
  const end = s.charCodeAt(p) === 47;
  if (end) p += 1;
  if (!isAlpha(s.charCodeAt(p))) return null;
  const nameStart = p;
  while (p < s.length && !isSpace(s.charCodeAt(p)) && s.charCodeAt(p) !== 47 && s.charCodeAt(p) !== 62) p += 1;
  const name = asciiLower(s.slice(nameStart, p));
  let href = null;
  for (;;) {
    while (p < s.length && (isSpace(s.charCodeAt(p)) || s.charCodeAt(p) === 47)) p += 1;
    if (p >= s.length) return EOF;
    if (s.charCodeAt(p) === 62) return { tag: { name, end, href }, after: p + 1 };
    const attrStart = p;
    p += 1;
    while (p < s.length) {
      const c = s.charCodeAt(p);
      if (isSpace(c) || c === 47 || c === 62 || c === 61) break;
      p += 1;
    }
    const attr = s.slice(attrStart, p);
    while (p < s.length && isSpace(s.charCodeAt(p))) p += 1;
    let value = "";
    if (s.charCodeAt(p) === 61) {
      p += 1;
      while (p < s.length && isSpace(s.charCodeAt(p))) p += 1;
      const q = s.charCodeAt(p);
      if (q === 34 || q === 39) {
        const close = s.indexOf(s[p], p + 1);
        if (close < 0) return EOF;
        value = s.slice(p + 1, close);
        p = close + 1;
      } else {
        const start = p;
        while (p < s.length && !isSpace(s.charCodeAt(p)) && s.charCodeAt(p) !== 62) p += 1;
        value = s.slice(start, p);
      }
    }
    if (href === null && asciiLower(attr) === "href") href = value;
  }
}

function skipBody(s, from, name) {
  let p = from;
  for (;;) {
    const off = s.indexOf("</", p);
    if (off < 0) return null;
    const at = off + 2;
    const after = at + name.length;
    if (s.length >= after && asciiLower(s.slice(at, after)) === name) {
      const c = s.charCodeAt(after);
      if (after >= s.length || isSpace(c) || c === 47 || c === 62) {
        const close = s.indexOf(">", after);
        return close < 0 ? null : close + 1;
      }
    }
    p = at;
  }
}

function emitTag(s, tag, after, open) {
  if (!tag.end && DROP_BODY_TAGS.has(tag.name)) return { html: "", next: skipBody(s, after, tag.name) };
  if (!ALLOWED_TAGS.has(tag.name)) return { html: "", next: after };
  const name = tag.name;
  const isVoid = VOID_TAGS.has(name);
  if (tag.end) {
    let html = "";
    const at = open.lastIndexOf(name);
    if (at >= 0) {
      const closed = open.splice(at);
      for (let k = closed.length - 1; k >= 0; k -= 1) html += `</${closed[k]}>`;
    }
    return { html, next: after };
  }
  if (!isVoid && open.length >= MAX_DEPTH) return { html: "", next: after };
  let html = `<${name}`;
  const href = name === "a" && tag.href !== null ? safeHref(tag.href) : null;
  if (href !== null) html += ` href="${escapeText(href)}"`;
  html += ">";
  if (!isVoid) open.push(name);
  return { html, next: after };
}

/** Rebuilds clipboard HTML from the allowlist (`src/sanitize.rs` states the rules). */
export function sanitizeHtml(raw, maxBytes = MAX_CLIPBOARD_BYTES) {
  const s = String(raw);
  const bytes = new TextEncoder().encode(s).byteLength;
  if (bytes > maxBytes) {
    throw makeError("PAYLOAD_TOO_LARGE", `clipboard HTML exceeds ${maxBytes} byte cap`);
  }
  let out = "";
  const open = [];
  let i = 0;
  let textStart = 0;
  while (i < s.length) {
    if (s.charCodeAt(i) !== 60) {
      i += 1;
      continue;
    }
    out += escapeText(decodeEntities(s.slice(textStart, i)));
    const c1 = s.charCodeAt(i + 1);
    let next;
    if (c1 === 33 && s.startsWith("<!--", i)) {
      const e = s.indexOf("-->", i + 4);
      next = e < 0 ? null : e + 3;
    } else if (c1 === 33 || c1 === 63) {
      const e = s.indexOf(">", i);
      next = e < 0 ? null : e + 1;
    } else {
      const parsed = parseTag(s, i);
      if (parsed === EOF) {
        next = null;
      } else if (parsed === null) {
        out += "&lt;";
        next = i + 1;
      } else {
        const emitted = emitTag(s, parsed.tag, parsed.after, open);
        out += emitted.html;
        next = emitted.next;
      }
    }
    if (next === null) {
      textStart = s.length;
      break;
    }
    i = next;
    textStart = next;
  }
  out += escapeText(decodeEntities(s.slice(textStart)));
  while (open.length) out += `</${open.pop()}>`;
  return out;
}

// Sanitized tags are balanced, and literal angle brackets occur only in tags.
function plainText(clean) {
  let text = "";
  let atLineStart = true;
  let separator = "";
  let annotationDepth = 0;
  for (const [run, tag] of clean.matchAll(/<\/?([a-z0-9]+)[^>]*>|[^<]+/g)) {
    if (tag === "rt" || tag === "rp") {
      annotationDepth += run[1] === "/" ? -1 : 1;
      continue;
    }
    if (annotationDepth) continue;
    if (tag && !VOID_TAGS.has(tag)) {
      if (BLOCK_TAGS.has(tag) && !atLineStart) separator = "\n";
      continue;
    }
    const value = tag ? "\n" : decodeEntities(run);
    text += separator + value;
    atLineStart = value.endsWith("\n");
    separator = "";
  }
  return text;
}

const CRC32 = Uint32Array.from({ length: 256 }, (_, c) => {
  for (let bit = 0; bit < 8; bit++) c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0);
  return c;
});

export function crc32Ieee(bytes) {
  const advance = c => (c >>> 8) ^ CRC32[c & 255];
  let crc = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) crc = advance(crc ^ bytes[i]);
  return (~crc) >>> 0;
}

/** Keeps `ALLOWED_PNG_CHUNKS` in order after the checks `src/sanitize.rs` states. */
export function sanitizePng(rawBytes, maxBytes = MAX_CLIPBOARD_BYTES) {
  const bytes = rawBytes instanceof Uint8Array ? rawBytes : new Uint8Array(rawBytes);
  if (bytes.byteLength > maxBytes) {
    throw makeError("PAYLOAD_TOO_LARGE", `PNG payload exceeds ${maxBytes} byte cap`);
  }
  if (bytes.byteLength < 8 || PNG_SIGNATURE.some((b, i) => bytes[i] !== b)) {
    throw makeError("INVALID_PNG_SIGNATURE", "invalid PNG signature");
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const kept = [PNG_SIGNATURE];
  let pos = 8;
  while (pos < bytes.byteLength) {
    if (bytes.byteLength - pos < 12) throw makeError("TRUNCATED_CHUNK", "truncated PNG chunk");
    const len = view.getUint32(pos, false);
    if (len > bytes.byteLength - pos - 12) throw makeError("TRUNCATED_CHUNK", "truncated PNG chunk");
    const typeBytes = bytes.subarray(pos + 4, pos + 8);
    const kind = String.fromCharCode(...typeBytes);
    if (!typeBytes.every(isAlpha)) throw makeError("INVALID_CHUNK_TYPE", `invalid PNG chunk type ${kind}`);
    const dataEnd = pos + 8 + len;
    if (crc32Ieee(bytes.subarray(pos + 4, dataEnd)) !== view.getUint32(dataEnd, false)) {
      throw makeError("BAD_CHUNK_CRC", `PNG chunk ${kind} CRC mismatch`);
    }
    if (pos === 8 && kind !== "IHDR") throw makeError("MISSING_IHDR", "PNG must begin with IHDR");
    if (ALLOWED_PNG_CHUNKS.has(kind)) {
      kept.push(bytes.subarray(pos, dataEnd + 4));
    } else if (isAlpha(typeBytes[0]) && typeBytes[0] <= 90) {
      throw makeError("UNKNOWN_CRITICAL_CHUNK", `PNG critical chunk ${kind} is not allowed`);
    }
    pos = dataEnd + 4;
    if (kind === "IEND") {
      const out = new Uint8Array(kept.reduce((n, part) => n + part.byteLength, 0));
      let cursor = 0;
      for (const part of kept) {
        out.set(part, cursor);
        cursor += part.byteLength;
      }
      return out;
    }
  }
  throw pos === 8
    ? makeError("MISSING_IHDR", "PNG must begin with IHDR")
    : makeError("MISSING_IEND", "PNG stream missing IEND");
}

/** Grant names from grant lines (the first word of each) or from an iterable of names. */
function grantNames(grants) {
  if (typeof grants === "string") {
    return new Set(grants.split("\n").map((line) => line.trim().split(/\s+/)[0]).filter(Boolean));
  }
  return new Set(grants && typeof grants[Symbol.iterator] === "function" ? grants : []);
}

/**
 * A session over `env.clipboard` (or `env.navigator.clipboard`), read only once a call
 * is admitted. Each call takes the door's call context `{ grants, userActivation,
 * foreground }`; a missing value refuses, checked in the door's order: grant, user
 * activation, foreground.
 */
export function createClipboardSession(env = globalThis) {
  const clipboardNow = () => env?.clipboard ?? env?.navigator?.clipboard ?? null;
  const ClipboardItemCtor = env?.ClipboardItem ?? null;
  const BlobCtor = env?.Blob ?? globalThis.Blob;
  const maxBytes = typeof env?.maxBytes === "number" ? env.maxBytes : MAX_CLIPBOARD_BYTES;
  let destroyed = false;

  /** Refuses, or answers the clipboard to use: it is read only after admission. */
  function admit(operation, context, grant, needsActivation) {
    if (destroyed) throw makeError("SESSION_DESTROYED", `${PACKAGE_ID} session is destroyed`);
    const call = context ?? {};
    if (!grantNames(call.grants).has(grant)) {
      throw makeError("GRANT_DENIED", `${operation} needs the ${grant} grant`);
    }
    if (needsActivation && call.userActivation !== true) {
      throw makeError("USER_ACTIVATION_REQUIRED", `${operation} requires user activation`);
    }
    if (call.foreground !== true) {
      throw makeError("FOREGROUND_REQUIRED", `${operation} requires foreground state`);
    }
    return clipboardNow();
  }

  async function writeItem(clipboard, operation, parts) {
    if (typeof clipboard?.write !== "function" || typeof ClipboardItemCtor !== "function") {
      throw makeError("UNAVAILABLE", `navigator.clipboard.write is unavailable for ${operation}`);
    }
    // The Promise<Blob> goes into the item synchronously, inside the activation (LLP 1172.008.000 §3.7).
    const entries = {};
    for (const [type, data] of Object.entries(parts)) {
      entries[type] = Promise.resolve(new BlobCtor([data], { type }));
    }
    await clipboard.write([new ClipboardItemCtor(entries)]);
  }

  return {
    packageId: PACKAGE_ID,
    sliceName: SLICE_NAME,

    async readText(context) {
      const clipboard = admit("readText", context, "clipboard.read", true);
      if (typeof clipboard?.readText !== "function") {
        throw makeError("UNAVAILABLE", "navigator.clipboard.readText is unavailable");
      }
      const value = await clipboard.readText();
      // A browser answers "" when the clipboard holds no text.
      if (typeof value !== "string" || value === "") return { text: null };
      if (new TextEncoder().encode(value).byteLength > maxBytes) {
        throw makeError("PAYLOAD_TOO_LARGE", `clipboard text exceeds ${maxBytes} byte cap`);
      }
      return { text: value };
    },

    async writeText(text, context) {
      const clipboard = admit("writeText", context, "clipboard.write", false);
      const value = String(text);
      if (new TextEncoder().encode(value).byteLength > maxBytes) {
        throw makeError("PAYLOAD_TOO_LARGE", `clipboard text exceeds ${maxBytes} byte cap`);
      }
      if (typeof clipboard?.writeText !== "function") {
        throw makeError("UNAVAILABLE", "navigator.clipboard.writeText is unavailable");
      }
      await clipboard.writeText(value);
    },

    async writeHtml(rawHtml, context) {
      const clipboard = admit("writeHtml", context, "clipboard.write", false);
      const clean = sanitizeHtml(String(rawHtml), maxBytes);
      await writeItem(clipboard, "writeHtml", { "text/html": clean, "text/plain": plainText(clean) });
      return clean;
    },

    async writePng(png, context) {
      const clipboard = admit("writePng", context, "clipboard.write", false);
      if (!(png instanceof Uint8Array || png instanceof ArrayBuffer || Array.isArray(png))) {
        throw makeError("INVALID_ARGUMENT", "writePng takes PNG bytes");
      }
      let clean;
      try {
        clean = sanitizePng(png, maxBytes);
      } catch (err) {
        if (err.code === "PAYLOAD_TOO_LARGE") throw err;
        throw makeError("INVALID_PNG", err.code);
      }
      await writeItem(clipboard, "writePng", { "image/png": clean });
    },

    destroy() {
      destroyed = true;
    },

    isDestroyed() {
      return destroyed;
    },
  };
}

/**
 * A refusal's string code: the host takes no other. A browser's `DOMException` has a numeric
 * legacy `code`, which is 0 for a permission the person denied.
 */
function refusalCode(err) {
  if (err?.name === "NotAllowedError") return "PERMISSION_DENIED";
  return typeof err?.code === "string" ? err.code : "UNAVAILABLE";
}

/**
 * The runtime's entry (`host/web-js/modules.js` calls `implementation(context)`): a session
 * over the page's clipboard whose call context is the app's grant lines, the page's
 * foreground and the browser's transient user activation. `host` is the page's globals;
 * `host.navigator.clipboard` is read only by an admitted call.
 */
export function implementation(context, host = globalThis) {
  const session = createClipboardSession({
    get clipboard() {
      return host.navigator?.clipboard ?? null;
    },
    ClipboardItem: host.ClipboardItem ?? null,
    Blob: host.Blob ?? globalThis.Blob,
  });
  const callContext = () => ({
    grants: context?.grants ?? "",
    foreground: context?.foreground?.() === true,
    userActivation: host.navigator?.userActivation?.isActive === true,
  });
  const answer = (run) => run().then(
    (value) => value ?? null,
    (err) => ({ error: refusalCode(err) }),
  );
  return {
    readText: () => answer(() => session.readText(callContext())),
    writeText: (args) => answer(() => session.writeText(args?.text, callContext())),
    writeHtml: (args) => answer(() => session.writeHtml(args?.html, callContext())),
    writePng: (args) => answer(() => session.writePng(args?.png, callContext())),
    destroy: () => session.destroy(),
  };
}
