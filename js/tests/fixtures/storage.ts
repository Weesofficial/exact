import type { Storage } from "../../../vendor/ibex/crates/ibex2/src/bindings/storage";
type Store = { get(name:string):string|null; set(name:string,value:string):void; forget(name:string):void };
const appId = "dev.exact.storage-test";
const grants = "fs.read app:/data\nfs.write app:/data\nfs.write app:/cache/widget-hidden\nfs.write app:/cache/widget-copy\nfs.read doc:/\nfs.write doc:/\ndoc.keep\nsqlite.open app:/data/notes.db\nnet.fetch https://example.test\nsecret.keep session\nfs.read bundle:/Resources/shipped\n";

// Work queued behind whatever the module started last, the way an app serializes its
// database operations. The second answer's storage calls run in a later microtask.
let tail: Promise<unknown> = Promise.resolve();
let saves: Promise<unknown> = Promise.resolve(), saveError = "";
let shared: Promise<{text:string}>;
let nativeLeaseBody = "";

// Background work (LLP 1097): the last save started and not awaited, and
// the last failure a background step reported to the app.
let saving: Promise<unknown> = Promise.resolve(), lastError = "";
let compressAndWrite = 0;
const slept: string[] = [];
const bytes = (value: string) => new Uint8Array(Array.from(value).map(c => c.charCodeAt(0)));

// Writes an answer starts and does not await (kanban F22): the answer is
// given before they land, and they must land all the same.
function answer(source:string, args:unknown[], store:Store, storage:Storage, native:any) {
  const op = String(args[0]), value = String(args[1]);
  if (op === "shared-live" || op === 'letgo-shared') {
    shared = fetch("https://example.test/shared").then(async () => {
      await storage.fs.atomicWriteFile(storage.fs.directories.data + "/shared", new Uint8Array([1]));
      if (op === 'shared-live') {
        store.set("session", value);
      }
      return {text: value};
    });
    return shared;
  }
  if (op === "shared-wait") return shared.then(() => ({text: "waited"}));
  const song = storage.fs.directories.data + "/song";
  if (op === "storage-handoff") {
    const opened = storage.sqlite.open("app:/data/notes.db");
    const getter = (globalThis as any).__exact_storage_promise;
    const raw = getter?.();
    return opened.then(async db => {
      const leaked = raw && await raw;
      await db.close();
      return {text: leaked ? "raw database exposed" : "private"};
    });
  }
  if (op === "read-before-exclusive") {
    const pending = storage.fs.readFile(storage.fs.directories.data + "/native-order");
    return store.exclusive("session", () => { nativeLeaseBody = value; })
      .then(() => pending)
      .then(bytes => ({text: new TextDecoder().decode(bytes) + " " + nativeLeaseBody}));
  }
  if (op === "exclusive-only") {
    return store.exclusive("session", () => {
      store.set("session", value);
      return {text: "entered " + value};
    });
  }
  if (op === "worker-retirement") {
    return (async () => {
      const db = await storage.sqlite.open("app:/data/notes.db");
      const first = db.execute("INSERT INTO notes VALUES ('submitted')");
      const orphan = storage.fs.atomicWriteFile(song + "-orphan", bytes(value));
      first.catch(() => storage.fs.atomicWriteFile(song + "-reaction", bytes(value)).catch(() => {}));
      orphan.catch(() => {});
      await Promise.all([first, orphan]);
      await db.close();
      return {text: "written"};
    })();
  }
  if (op === "timeout-queue") {
    const first = storage.fs.atomicWriteFile(song, bytes(value));
    const orphan = storage.fs.atomicWriteFile(song + "-orphan", bytes(value));
    first.catch(() => storage.fs.atomicWriteFile(song + "-reaction", bytes(value)).catch(() => {}));
    orphan.catch(() => {});
    return Promise.all([first, orphan]).then(() => ({text: "written"}));
  }
  // The summary's edit: answered from memory, saved unawaited, in the answer.
  if (op === "save") {
    saving = storage.fs.atomicWriteFile(song, bytes(value)).catch((e) => { lastError = String(e.code); });
    return {text:"saved " + value};
  }
  // The same save chained behind the last one: issued when that lands.
  if (op === "save-chained") {
    saving = saving.then(() => storage.fs.atomicWriteFile(song, bytes(value))).catch((e) => { lastError = String(e.code); });
    return {text:"saved " + value};
  }
  // An answer that awaits background work: waits with the module.
  if (op === "await-saving") return saving.then(() => ({text:"after " + lastError}));
  if (op === 'await-saving-native' || op === 'await-shared-native') {
    return (async (): Promise<{ text: string }> => {
      await (op === 'await-shared-native' ? shared : saving);
      const result = native.call({ value });
      store.set('session', value);
      return { text: String(result.text) };
    })();
  }
  if (op === 'await-saving-file') {
    return (async (): Promise<{ text: string }> => {
      await saving;
      await storage.fs.atomicWriteFile(storage.fs.directories.data + '/resumed', bytes(value));
      return { text: value };
    })();
  }
  // 258 writes at once: one in flight, 256 waiting, the 258th refused.
  if (op === "flood") {
    const codes: Promise<string>[] = [];
    for (let i = 0; i < 258; i++) codes.push(storage.fs.writeFile(storage.fs.directories.data + "/flood", bytes(String(i))).then(() => "ok", (e) => String(e.code)));
    return codes[257].then((code) => ({text:code}));
  }
  // What a background step may not do: fetch, or call the native module.
  if (op === "save-then-fetch") {
    storage.fs.atomicWriteFile(song, bytes(value)).then(() => fetch("https://example.test/later")).catch((e) => { lastError = e.message; });
    return {text:"saved " + value};
  }
  if (op === "save-then-native") {
    storage.fs.atomicWriteFile(song, bytes(value)).then(() => native.call({value})).catch((e) => { lastError = e.message; });
    return {text:"saved " + value};
  }
  // What background work may do: draw randomness, after a write alone, after a combinator over one, or after a
  // database's own step (LLP 1069.005 D3).
  if (op === "save-then-draw" || op === "save-all-then-draw" || op === "query-then-draw") {
    const draw = () => { lastError = crypto.randomUUID().length + "/" + crypto.getRandomValues(new Uint8Array(4)).length; };
    const work = op === "query-then-draw" ? storage.sqlite.open("app:/data/notes.db").then(db => db.query("SELECT 1 AS one").then(draw).finally(() => db.close()))
      : (op === "save-all-then-draw" ? Promise.all([storage.fs.writeFile(song, bytes(value))]) : storage.fs.writeFile(song, bytes(value))).then(draw);
    work.catch((e) => { lastError = e.message; });
    return {text:"saved " + value};
  }
  // A background write that fails: its promise rejects, as on the web.
  if (op === "save-bad") {
    storage.fs.writeFile(storage.fs.directories.data + "/absent/file", bytes(value)).catch((e) => { lastError = String(e.code); });
    return {text:"saved " + value};
  }
  if (op === "reject") { Promise.reject(new Error("lost " + value)); return {text:"answered"}; }
  // A database opened by the answer and left open by its chain, which throws (LLP 1097 D7).
  if (op === "open-leak") {
    storage.sqlite.open("app:/data/notes.db").then(() => { throw new Error("leaked " + value); });
    return {text:"answered"};
  }
  if (op === "last-error") return {text:lastError};
  if (op === "reset-error") { lastError = ""; return {text:"reset"}; }
  // Each part appended to one log, awaited in turn: two such answers
  // interleave at their awaits, as two async calls do on the web (D4.5).
  if (op === "append") {
    return (async () => {
      for (const part of value.split(",")) await storage.fs.appendFile(storage.fs.directories.data + "/log", bytes(part + ";"));
      return {text:value};
    })();
  }
  if (op === "unawaited") {
    storage.fs.atomicWriteFile(storage.fs.directories.data + "/unawaited", new Uint8Array(Array.from(value).map(c=>c.charCodeAt(0))));
    return {text:"answered"};
  }
  // drums R10: a value given at once, its save chained behind a promise
  // already resolved, so the write begins in the checkpoint after the call.
  if (op === "deferred") {
    saves = saves.then(() => storage.fs.atomicWriteFile(storage.fs.directories.data + "/deferred", new Uint8Array(Array.from(value).map(c=>c.charCodeAt(0)))))
      .catch((e) => { saveError = String(e); });
    return {text:"answered" + saveError};
  }
  if (op === "queued" || op === "queued-sync") {
    tail = tail.then(async () => {
      await storage.fs.mkdir(storage.fs.directories.data + "/queued");
      await storage.fs.atomicWriteFile(storage.fs.directories.data + "/queued/file", new Uint8Array(Array.from(value).map(c=>c.charCodeAt(0))));
    });
    return op === "queued-sync" ? {text:"answered"} : Promise.resolve({text:"answered"});
  }
  return work(source, args, store, storage, native);
}

let busyOnceDone = false;
let held: {close(): Promise<void>} | null = null;
let kept: any = null;
async function work(_source:string, args:unknown[], store:Store, storage:Storage, native:{available:boolean; call(request:Record<string,unknown>):Record<string,unknown>; later(request:Record<string,unknown>):Promise<Record<string,unknown>>}|null) {
  const op = String(args[0]), value = String(args[1]);
  if (op === 'later') {
    if (!native?.available) return {text: 'no native module'};
    try { return {text:String((await native!.later({value})).text)}; }
    catch(error:any) { return {text:'refused: ' + error.message}; }
  }
  if (op === 'native-probe') {
    let sync: string;
    try { native!.call({op: 'ping'}); sync = 'answered'; }
    catch (e: any) { sync = e.name + '|' + e.message; }
    try { await native!.later({op: 'ping'}); return {text: 'resolved'}; }
    catch (e: any) { return {text: [native!.available, sync, e.name, e.message].join('|')}; }
  }
  if (op === 'native-direct') return {text: String(native!.call({value}).text)}; // no bake branch
  // A package's synchronous form beside the app's own native module (native_later.rs).
  if (op === 'native-extension') return {text: String(native!.call({extension: 'pkg', sync: 'echo', args: {value}}).text)};
  // The app's own call that only carries an `extension` field stays with its module.
  if (op === 'native-extension-field') return {text: String(native!.call({value, extension: '.txt'}).text)};
  // A number each way across the native seam, read back exactly (native_later.rs).
  if (op === 'native-number') return {text: String(native!.call({n: Number(value)}).text)};
  if (op === 'later-number') return {text: String((await native!.later({n: Number(value)})).text)};
  // A turn over its budget the first time, then at once (a load-caused refusal asked again: overrun.rs).
  if (op === 'busy-once') { if (!busyOnceDone) { busyOnceDone = true; let acc = 0; for (let i = 0; i < 30000000; i++) acc = (acc + i * 7) % 1000003; return {text: String(acc)}; } return {text: 'answered'}; }
  // A turn of the module's own work, `value` iterations long (the turn budget's test: turn_budget.rs).
  if (op === 'busy') { let acc = 0; for (let i = 0, n = Number(value); i < n; i++) acc = (acc + i * 7) % 1000003; return {text: String(acc)}; }
  if (op === 'native' || op === 'native-fetch') {
    if (!native?.available) return {text: 'no native module'};
    try {
      if(op === 'native-fetch') await fetch('https://example.test/native');
      return {text:String(native!.call({value}).text)};
    } catch(error:any) { return {text:error.message}; }
  }
  if (op === "placeholder") return {text: ""};
  // One connection across answers, as an app keeps its database open: what a
  // statement or a batch (its statements split at ";") counted, and the keys
  // the app is given.
  if (op === "kept-execute" || op === "kept-batch") {
    if (!kept) kept = await storage.sqlite.open("app:/data/notes.db");
    const results = op === "kept-execute" ? [await kept.execute(value)]
      : await kept.transaction(value.split(";").map((sql: string) => ({sql})));
    return {text: results.map((r: any) => r.changes + " " + Object.keys(r).join(",")).join("; ")};
  }
  if (op === "doc-file-codes") {
    const out: string[] = [];
    for (const path of [value, value + "/child"]) {
      for (const step of [
        () => storage.fs.readdir(path),
        () => storage.fs.mkdir(path),
        () => storage.fs.rm(path),
      ]) {
        try { await step(); out.push("allowed"); }
        catch (error: any) { out.push(error.kind + " " + error.code); }
      }
    }
    return {text: out.join(" ")};
  }
  if (op === "doc-link") {
    const steps = [
      () => storage.fs.readFile(value),
      () => storage.fs.writeFile(value, bytes("written")),
      () => storage.fs.appendFile(value, bytes("appended")),
      () => storage.fs.atomicWriteFile(value, bytes("atomic")),
      () => storage.fs.stat(value),
      () => storage.fs.readdir(value),
      () => storage.fs.mkdir(value),
      () => storage.fs.rm(value),
    ];
    const out: string[] = [];
    for (const step of steps) {
      try { await step(); out.push("allowed"); }
      catch (error: any) { out.push(error.message.includes("doc:/") ? "refused" : "wrong namespace"); }
    }
    return {text: out.join(" ")};
  }
  // LLP 1069.010.000 D5: what the host keeps, watched, and one forgotten.
  if (op === "kept") {
    storage.fs.watch("doc:/");
    const listed = await storage.fs.recentDocuments();
    await storage.fs.forgetDocument(value);
    let again = "";
    try { await storage.fs.forgetDocument(value); } catch (e: any) { again = e.code; }
    const left = (await storage.fs.recentDocuments()).length;
    return {text: [listed.map((d) => `${d.path} ${d.kind} ${d.mode}`).join(","), left, again].join(" | ")};
  }
  if (op === "kept-forget") {
    let err = "ok";
    try { await storage.fs.forgetDocument(value); }
    catch (e: any) { err = `${e.kind} ${e.code}`; }
    const keptNow = (await storage.fs.recentDocuments()).map((d) => d.path).join(",");
    return {text: `${err} | ${keptNow}`};
  }
  // LLP 1069.010.000 D4: the app's own atomic save of a kept file.
  if (op === "kept-save") {
    try { await storage.fs.atomicWriteFile(value, new TextEncoder().encode("saved")); }
    catch (e: any) { return {text: `${e.kind} ${e.code}`}; }
    return {text: (await storage.fs.recentDocuments()).map((d) => d.path).join(",")};
  }
  // LLP 1069.010.000 D1, D2a: the answer watches a chosen file and its
  // folder, and a write that expects a stale stat is refused.
  if (op === "doc-watch") {
    const folder = value.slice(0, value.lastIndexOf("/"));
    storage.fs.watch(value);
    storage.fs.watch(folder, { recursive: true });
    const read = await storage.fs.stat(value), out: string[] = [];
    await storage.fs.writeFile(value, bytes("someone else's longer text"));
    try { await storage.fs.atomicWriteFile(value, bytes("mine"), { expect: read }); out.push("written"); }
    catch (e: any) { out.push(e.kind + " " + e.code); }
    await storage.fs.atomicWriteFile(value, bytes("mine"), { expect: await storage.fs.stat(value) });
    out.push("then written");
    return {text: out.join(" ")};
  }
  // A folder the person chose (LLP 1069.010 D1), `value` its `doc:` path:
  // listed, read, written beside, and refused past what it holds.
  if (op === "doc") {
    const out: string[] = [], text = (b: ArrayBuffer) => String.fromCharCode(...new Uint8Array(b));
    for (const name of await storage.fs.readdir(value)) {
      const stat = await storage.fs.stat(value + "/" + name);
      out.push(name + (stat.isDirectory ? "/" + stat.size : "=" + text(await storage.fs.readFile(value + "/" + name))));
    }
    await storage.fs.writeFile(value + "/new.txt", new Uint8Array([104, 105]));
    out.push("new=" + text(await storage.fs.readFile(value + "/new.txt")));
    await storage.fs.rm(value + "/new.txt");
    const steps: (() => Promise<unknown>)[] = [
      () => storage.fs.readFile(value + "/absent"),
      () => storage.fs.readFile(value + "/../escape"),
      () => storage.fs.readFile(value + "/sub"),
      () => storage.fs.readdir(value + "/a.txt"),
      () => storage.fs.rm(value + "/sub"),
      () => storage.fs.rm(value),
      () => storage.fs.rename(value + "/a.txt", value + "/b.txt"),
      () => storage.fs.readFile("doc:/999999/a.txt"),
      () => storage.fs.readFile("app:/data/note"),
    ];
    for (const step of steps) {
      try { await step(); out.push("ok"); } catch (e: any) { out.push(e.kind + " " + e.code); }
    }
    return {text: out.join(" ")};
  }
  // LLP 1069.010 D1 (2026-10-26): a chosen file copied by the host into an
  // app file, its size read back, and the copies still refused.
  if (op === "doc-copy") {
    const out: string[] = [], folder = value.slice(0, value.lastIndexOf("/"));
    const steps: (() => Promise<unknown>)[] = [
      () => storage.fs.copyFile(value, "app:/data/copied").then(() => storage.fs.stat("app:/data/copied")).then((s) => "copied " + s.size),
      () => storage.fs.copyFile(value, "app:/cache/ungranted"),
      () => storage.fs.copyFile(value, folder + "/copy"),
      () => storage.fs.copyFile("app:/data/copied", folder + "/copy"),
      () => storage.fs.rename(value, "app:/data/moved"),
    ];
    for (const step of steps) {
      try { const r = await step(); out.push(typeof r === "string" ? r : "ok"); } catch (e: any) { out.push(e.kind + " " + e.code); }
    }
    return {text: out.join(" ")};
  }
  // `fs.compressImage` from a chosen document (LLP 1069.002 A1.13): the
  // record's path, type, width and height, then each refusal's name and code.
  if (op === "doc-compress") {
    const out: string[] = [], folder = value.slice(0, value.lastIndexOf("/"));
    const steps: (() => Promise<unknown>)[] = [
      () => storage.fs.compressImage(value, "app:/data/from-doc.jpg", { maxDimension: 32, maxBytes: 2_000_000 })
        .then((r) => [r.path, r.type, r.width, r.height].join(" ")),
      () => storage.fs.compressImage(value, "app:/cache/ungranted.jpg", { maxDimension: 32, maxBytes: 2_000_000 }),
      () => storage.fs.compressImage("app:/data/from-doc.jpg", folder + "/copy.jpg", { maxDimension: 32, maxBytes: 2_000_000 }),
    ];
    for (const step of steps) {
      try { const r = await step(); out.push(typeof r === "string" ? r : "ok"); } catch (e: any) { out.push(e.name + " " + e.code); }
    }
    return {text: out.join("\n")};
  }
  // Ledger's shape (ledger F12): every answer queued on one chain, a listing
  // that reads, and a save that refuses bad input before touching storage.
  if (op === "count" || op === "invalid") {
    const run = tail.then(async () => {
      if (op === "invalid") return {text: "invalid"};
      const db = await storage.sqlite.open("app:/data/notes.db");
      try {
        await db.execute("CREATE TABLE IF NOT EXISTS notes (body TEXT UNIQUE)");
        const rows = await db.query("SELECT count(*) FROM notes");
        return {text: value + ":" + String(rows.rows[0][0])};
      } finally { await db.close(); }
    });
    tail = run.catch(() => {});
    return run;
  }
  // A write, then a timer once it lands: refused to a call let go meanwhile,
  // whose chain still runs (LLP 1027.000 D1: its timer would never run).
  if (op === "write-then-sleep") {
    return storage.fs.writeFile(storage.fs.directories.data + "/slept", bytes(value)).then(() => {
      try { setTimeout(() => {}, 10); slept.push(value + " armed"); }
      catch (e) { slept.push(value + " refused: " + e.message); }
      return {text: value};
    });
  }
  if (op === "slept") return {text: slept.join("; ")};
  if (op === "serial") {
    const run = tail.then(async () => {
      const db = await storage.sqlite.open("app:/data/notes.db");
      try {
        await db.execute("CREATE TABLE IF NOT EXISTS notes (body TEXT UNIQUE)");
        await db.execute("INSERT OR IGNORE INTO notes VALUES (?)", [value]);
        const rows = await db.query("SELECT count(*) FROM notes");
        return {text: value + ":" + String(rows.rows[0][0])};
      } finally { await db.close(); }
    });
    tail = run.catch(() => {});
    return run;
  }
  const path = storage.fs.directories.data + "/note";
  // LLP 1027.005's fixture: file identity selects the cached status; supplied
  // time decides whether that answer needs fetching again, without ambient time.
  if (op === "status") {
    let saved: {text:string; expires:number};
    try {
      const bytes = await storage.fs.readFile(storage.fs.directories.data + "/status-" + value);
      saved = JSON.parse(String.fromCharCode(...new Uint8Array(bytes)));
    } catch (_) { return {text:"empty"}; }
    const minute = Number(args[2]);
    if (minute <= saved.expires) return {text:saved.text};
    const result = await fetch("https://example.test/status/" + value + "?minute=" + minute);
    return {text:await result.text()};
  }
  if (op === "ordered") {
    const ordered = storage.fs.directories.data + "/ordered";
    let before = "";
    try { before = String.fromCharCode(...new Uint8Array(await storage.fs.readFile(ordered))); } catch (_) {}
    await storage.fs.atomicWriteFile(ordered, new Uint8Array(Array.from(before + value).map(c => c.charCodeAt(0))));
    store.set("session", value);
    return {text: value};
  }
  if (op === "write-only") {
    await storage.fs.atomicWriteFile('app:/cache/widget-hidden', new Uint8Array([1]));
    return {text:'written'};
  }
  if (op === "copy-to-write-only") {
    await storage.fs.copyFile(path, 'app:/cache/widget-copy');
    return {text:'copied'};
  }
  if (op === "file" || op === "file-kept") {
    await storage.fs.atomicWriteFile(path, new Uint8Array(Array.from(value).map(c=>c.charCodeAt(0))));
    const bytes = new Uint8Array(await storage.fs.readFile(path));
    if (op === "file-kept") store.set("session", value);
    return { text: String.fromCharCode(...bytes) };
  }
  if (op === "library") {
    try { return {text:String.fromCharCode(...new Uint8Array(await storage.fs.readFile(path)))}; }
    catch (_) { return {text:"empty"}; }
  }
  // A file the app ships, under `bundle:` (LLP 1133.007 D6).
  if (op === "bundle-read") {
    try { return {text: String.fromCharCode(...new Uint8Array(await storage.fs.readFile("bundle:/Resources/shipped/hello.txt")))}; }
    catch (e:any) { return {text: e.name + " " + e.code}; }
  }
  // A host with no `bundle:` directory (LLP 1133.007 D6).
  if (op === "absent-namespace") {
    try { await storage.fs.readFile("bundle:/Info.plist"); return {text: "ok"}; }
    catch (e:any) { return {text: e.name + " " + e.kind + " " + e.code}; }
  }
  // Refusals carry a stable code beside their message (kanban F28).
  if (op === "codes") {
    const data = storage.fs.directories.data, out: string[] = [];
    const steps: (() => Promise<unknown>)[] = [
      () => storage.fs.readFile(data + "/absent"),
      () => storage.fs.writeFile("app:/cache/no", new Uint8Array([1])),
      () => storage.fs.readdir(data + "/note"),
      () => storage.fs.mkdir(data + "/full").then(() => storage.fs.writeFile(data + "/full/x", new Uint8Array([1]))).then(() => storage.fs.rm(data + "/full")),
      () => storage.sqlite.open("app:/data/other.db"),
      // A folder where a file is read or copied from is EISDIR, as on the web; the copy makes no file.
      () => storage.fs.mkdir(data + "/folder").then(() => storage.fs.readFile(data + "/folder")),
      () => storage.fs.copyFile(data + "/folder", data + "/folder-copy"),
      () => storage.fs.stat(data + "/folder-copy"),
    ];
    for (const step of steps) {
      try { await step(); out.push("ok"); } catch (e:any) { out.push(e.kind + " " + e.code + " " + e.message); }
    }
    return {text: out.join("\n")};
  }
  // `fs.compressImage` (LLP 1069.002 A1): the record, then each refusal's
  // name and code, in one answer.
  if (op === "compress") {
    const data = storage.fs.directories.data, out: string[] = [];
    try {
      const r = await storage.fs.compressImage(data + "/in.jpg", data + "/out.jpg", { maxDimension: Number(value), maxBytes: 2_000_000 });
      const back = await storage.fs.readFile(r.path);
      out.push([r.path, r.type, r.size, r.width, r.height, back.byteLength].join(" "));
    } catch (e:any) { out.push(e.name + " " + e.code + " " + e.message); }
    const steps: (() => Promise<unknown>)[] = [
      () => storage.fs.compressImage(data + "/in.jpg", "app:/tmp/out.jpg", { maxDimension: 10, maxBytes: 10 }),
      () => storage.fs.compressImage(data + "/absent.jpg", data + "/x.jpg", { maxDimension: 10, maxBytes: 10000 }),
      () => storage.fs.compressImage(data + "/note", data + "/x.jpg", { maxDimension: 10, maxBytes: 10000 }),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/x.jpg", { maxDimension: 64, maxBytes: 1 }),
      () => storage.fs.compressImage(data + "/in.jpg", "doc:/1/x.jpg", { maxDimension: 10, maxBytes: 10 }),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/x.jpg", { maxDimension: 0, maxBytes: 10 }),
      () => (storage.fs.compressImage as any)(data + "/in.jpg", data + "/x.jpg"),
    ];
    for (const step of steps) {
      try { await step(); out.push("ok"); } catch (e:any) { out.push(e.name + " " + e.code + " " + e.message); }
    }
    return {text: out.join("\n")};
  }
  // An explicit `quality` (LLP 1069.002 A1.12): each record's type, size,
  // width and height, then each refusal's name and message, in one answer.
  if (op === "compress-quality") {
    const data = storage.fs.directories.data, out: string[] = [];
    const steps: (() => Promise<any>)[] = [
      () => storage.fs.compressImage(data + "/in.jpg", data + "/low.jpg", { maxDimension: 32, quality: 0.1 }),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/high.jpg", { maxDimension: 32, quality: 1 }),
      () => storage.fs.stat(data + "/high.jpg").then(high =>
        storage.fs.compressImage(data + "/in.jpg", data + "/capped.jpg", { maxDimension: 32, maxBytes: high.size, quality: 1 })),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/plain.png", { maxDimension: 32, maxBytes: 2_000_000, type: "image/png" }),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/quality.png", { maxDimension: 32, maxBytes: 2_000_000, quality: 0.1, type: "image/png" }),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/x.jpg", { maxDimension: 32, quality: 1.5 }),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/x.jpg", { maxDimension: 32, quality: NaN }),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/x.jpg", { maxDimension: 32, quality: null as any }),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/x.jpg", { maxDimension: 32 } as any),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/x.jpg", { maxDimension: 32, maxBytes: 0, quality: 2 }),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/x.jpg", { maxDimension: 32, quality: 0.5, type: "image/webp" as any }),
    ];
    for (const step of steps) {
      try { const r = await step(); out.push([r.type, r.size, r.width, r.height].join(" ")); }
      catch (e:any) { out.push(e.name + " " + e.message); }
    }
    return {text: out.join("\n")};
  }
  // `type: "image/png"` (LLP 1069.002 A1.11): the record and the file's
  // first 26 bytes (its IHDR's colour type last), then a type it refuses.
  if (op === "compress-png") {
    const data = storage.fs.directories.data, out: string[] = [];
    try {
      const r = await storage.fs.compressImage(data + "/in.png", data + "/out.png", { maxDimension: Number(value), maxBytes: 100_000, type: "image/png" });
      const back = new Uint8Array(await storage.fs.readFile(r.path));
      out.push([r.path, r.type, r.size, r.width, r.height, Array.from(back.subarray(0, 26)).join(",")].join(" "));
    } catch (e:any) { out.push(e.name + " " + e.code + " " + e.message); }
    try { await storage.fs.compressImage(data + "/in.png", data + "/x.webp", { maxDimension: 8, maxBytes: 100, type: "image/webp" as any }); out.push("ok"); }
    catch (e:any) { out.push(e.name + " " + e.code + " " + e.message); }
    return {text: out.join("\n")};
  }
  // `fs.transformImage` and `compressImage`'s edit (LLP 1133.019 D14, D15):
  // each record, then each refusal's name and code, in one answer.
  if (op === "transform") {
    const data = storage.fs.directories.data, out: string[] = [];
    const steps: (() => Promise<any>)[] = [
      () => storage.fs.transformImage(data + "/in.jpg", data + "/turned", { rotate: 90 }),
      () => storage.fs.transformImage(data + "/in.jpg", data + "/private", { flip: "horizontal", metadata: "no-location", type: "image/png", resizeWidth: 24 }),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/crop.jpg", { maxDimension: 100, maxBytes: 2_000_000, rotate: 90, crop: { x: 0, y: 0, width: 64, height: 24 } }),
      () => storage.fs.transformImage(data + "/in.jpg", data + "/x.jpg", { crop: { x: 100, y: 0, width: 4, height: 4 } }),
      () => storage.fs.transformImage(data + "/in.jpg", data + "/x.webp", { type: "image/webp" }),
      () => storage.fs.transformImage(data + "/in.jpg", "app:/tmp/x.jpg"),
      () => storage.fs.transformImage(data + "/in.jpg", data + "/x.jpg", { flip: "both" as any }),
      () => storage.fs.compressImage(data + "/in.jpg", data + "/x.jpg", { maxDimension: 10, maxBytes: 10_000, crop: { x: 0, y: 0, width: 0, height: 1 } }),
    ];
    for (const step of steps) {
      try {
        const r = await step();
        out.push([r.path, r.type, r.size, r.width, r.height, r.colorSpace, r.hdr, r.metadata, (await storage.fs.readFile(r.path)).byteLength].join(" "));
      } catch (e:any) { out.push(e.name + " " + e.code + " " + e.message); }
    }
    return {text: out.join("\n")};
  }
  // A compression the wait gives up on, then a write to the same path: the
  // write is what remains (LLP 1069.002 A1.5).
  if (op === "compress-abandoned") {
    const data = storage.fs.directories.data;
    // Seven trials at full size, the first fitting: a second or more.
    await storage.fs.compressImage(data + "/noise.bmp", data + "/slow.jpg", { maxDimension: 3000, maxBytes: 20_000_000 });
    return {text: "written"};
  }
  // The same, started and not awaited: background work (LLP 1097), with a
  // write queued behind it.
  if (op === "compress-background") {
    const data = storage.fs.directories.data;
    storage.fs.compressImage(data + "/noise.bmp", data + "/slow.jpg", { maxDimension: 3000, maxBytes: 20_000_000 })
      .then(() => { lastError = "written"; }, (e) => { lastError = String(e.code); });
    storage.fs.writeFile(data + "/slow.jpg", bytes("after")).catch(() => {});
    return {text: "started"};
  }
  // A compression and a write behind it, from one answer; asked again, it
  // waits only on a listing behind them (so the second call lets the first
  // go and does not compress).
  if (op === "compress-and-write") {
    if (compressAndWrite++) return storage.fs.readdir(storage.fs.directories.data).then(() => ({text: "again"}));
    const data = storage.fs.directories.data;
    const shrunk = storage.fs.compressImage(data + "/noise.bmp", data + "/slow.jpg", { maxDimension: 3000, maxBytes: 20_000_000 }).catch((e) => e.code);
    const wrote = storage.fs.writeFile(data + "/second", bytes("second"));
    return Promise.all([shrunk, wrote]).then(([code]) => ({text: String(code)}));
  }
  // `exactBodyFrom` (LLP 1108 D6 R2): the host reads the file into the
  // body. The reply's text, or the rejection's name, kind and message.
  if (op === "upload") {
    try {
      const r = await fetch("https://example.test/upload", { method: "POST", headers: { "content-type": "image/jpeg" }, exactBodyFrom: value } as any);
      return {text: r.status + " " + await r.text()};
    } catch (e:any) { return {text: e.name + " " + e.kind + " " + e.message}; }
  }
  // What `fetch` itself refuses, before any request: each a TypeError.
  if (op === "upload-refusals") {
    const url = "https://example.test/upload", data = storage.fs.directories.data, out: string[] = [];
    const inits: any[] = [
      { method: "POST", exactBodyFrom: 42 },
      { method: "POST", exactBodyFrom: "/tmp/photo.jpg" },
      { method: "POST", exactBodyFrom: data + "/../photo.jpg" },
      { method: "POST", exactBodyFrom: data + "/photo.jpg", body: "x" },
      { exactBodyFrom: data + "/photo.jpg" },
      { method: "HEAD", exactBodyFrom: data + "/photo.jpg" },
      { method: "POST", exactBodyFrom: data + "/" + "\ud800".repeat(1500) },
    ];
    for (const init of inits) {
      try { await fetch(url, init); out.push("sent"); } catch (e:any) { out.push(e.name + ": " + e.message); }
    }
    return {text: out.join("\n")};
  }
  // `exactBodyTo` (LLP 1108 D6 R2): the host writes a 2xx body to the file.
  // The status, what was written, the body and the header names, or the
  // rejection's name, kind and message.
  if (op === "download" || op === "download-missing") {
    try {
      const r = await fetch("https://example.test/" + op, { exactBodyTo: value } as any);
      return {text: [r.status, JSON.stringify((r as any).exactBodyTo), await r.text(), [...r.headers.keys()].join(",")].join(" ")};
    } catch (e:any) { return {text: e.name + " " + e.kind + " " + e.message}; }
  }
  if (op === "download-refusals") {
    const url = "https://example.test/download", data = storage.fs.directories.data, out: string[] = [];
    const inits: any[] = [
      { exactBodyTo: 42 },
      { exactBodyTo: "/tmp/photo.jpg" },
      { exactBodyTo: data + "/../photo.jpg" },
      { exactBodyTo: data + "/" + "\ud800".repeat(1500) },
      { method: "HEAD", exactBodyTo: data + "/photo.jpg" },
      { exactBodyTo: data + "/photo.jpg", exactStream: () => null },
      { exactBodyTo: data + "/photo.jpg", exactIndependentHttp: { maxResponseBytes: 1073741825 } },
      { exactIndependentHttp: { maxResponseBytes: 67108865 } },
    ];
    for (const init of inits) {
      try { await fetch(url, init); out.push("sent"); } catch (e:any) { out.push(e.name + ": " + e.message); }
    }
    return {text: out.join("\n")};
  }
  // An upload's progress (LLP 1016.000 D10): each
  // event as its mapper gets it, a `progress` of the bytes sent, then `load`.
  // (`upload-patient`: a deadline past the portable transport's own 30 s)
  if (op === "upload-progress" || op === "upload-patient") {
    return fetch("https://example.test/upload", { method: "POST", exactBodyFrom: value, exactUploadProgress: true, exactTimeout: op === "upload-patient" ? 60000 : 30000,
      exactStream: (e: any) => ({text: e.type === "progress" ? `progress ${e.loaded}/${e.total} ${e.lengthComputable}` : e.type === "load" ? `load ${e.status} ${e.data}` : `${e.type} ${e.kind} ${e.message}`}) } as any);
  }
  if (op === "upload-progress-refusals") {
    const url = "https://example.test/upload", exactStream = () => ({text: ""}), out: string[] = [];
    const inits: [string, any][] = [
      [url, { method: "POST", exactStream, exactUploadProgress: "yes" }],
      [url, { method: "POST", exactUploadProgress: true }],
      [url, { exactStream, exactUploadProgress: true }],
      ["wss://example.test/upload", { method: "POST", exactStream, exactUploadProgress: true }],
      [url, { exactStream, exactUploadProgress: true, exactLongPoll: { cursor: "since", from: "seq" } }],
      [url, { method: "POST", exactStream, exactUploadProgress: true, redirect: "manual" }],
      [url, { method: "POST", exactStream, exactTimeout: 30000 }],
      ["exact-native:", { method: "POST", exactStream, exactUploadProgress: true }],
    ];
    for (const [to, init] of inits) {
      try { await fetch(to, init); out.push("sent"); } catch (e:any) { out.push(e.name + ": " + e.message); }
    }
    return {text: out.join("\n")};
  }
  // `exactIdleTimeout` (LLP 1016.000 D11): what `fetch` refuses itself.
  if (op === "idle-refusals") {
    const socket = "wss://example.test/feed", exactStream = () => ({text: ""}), out: string[] = [];
    const inits: [string, any][] = [
      [socket, { exactStream, exactIdleTimeout: 0 }],
      [socket, { exactStream, exactIdleTimeout: 3600001 }],
      [socket, { exactStream, exactIdleTimeout: 1.5 }],
      [socket, { exactIdleTimeout: 60000 }],
      ["exact-native:", { exactStream, exactIdleTimeout: 60000 }],
      ["https://example.test/poll", { exactStream, exactIdleTimeout: 60000, exactLongPoll: { cursor: "since", from: "seq" } }],
      ["https://example.test/upload", { method: "POST", body: "x", exactStream, exactUploadProgress: true, exactIdleTimeout: 60000 }],
    ];
    for (const [to, init] of inits) {
      try { await fetch(to, init); out.push("sent"); } catch (e:any) { out.push(e.name + ": " + e.message); }
    }
    return {text: out.join("\n")};
  }
  // A stream option the host refuses: marked at bake as storage's refusal is, and plain in an answer.
  if (op === "stream-option-refused") {
    try { await fetch("wss://example.test/feed", { exactStream: () => ({text: ""}), exactTimeout: 60000 }); }
    catch (e:any) { return {text: e.name + ":" + e.kind + ":" + e.code + ":" + e.message}; }
    return {text: "sent"};
  }
  if (op === "stream-option-uncaught") return fetch("wss://example.test/feed", { exactStream: () => ({text: ""}), exactTimeout: 60000 });
  // `exactStreamOpen` (LLP 1016.000 D12): refusals, bake deferral, open head and terminal Response headers.
  if (op === "stream-open-refusals") {
    const url = "https://example.test/events", exactStream = () => ({text: ""}), out: string[] = [];
    const inits: [string, any][] = [
      [url, { exactStream, exactStreamOpen: "yes" }],
      [url, { exactStreamOpen: true }],
      ["wss://example.test/events", { exactStream, exactStreamOpen: true }],
      ["exact-native:", { exactStream, exactStreamOpen: true }],
      [url, { exactStream, exactStreamOpen: true, exactLongPoll: { cursor: "since", from: "seq" } }],
      [url, { method: "POST", body: "x", exactStream, exactStreamOpen: true, exactUploadProgress: true }],
    ];
    for (const [to, init] of inits) {
      try { await fetch(to, init); out.push("sent"); } catch (e:any) { out.push(e.name + ": " + e.message); }
    }
    return {text: out.join("\n")};
  }
  if (op === "stream-open-bake-mark") {
    try { await fetch("wss://example.test/events", { exactStream: () => ({text: ""}), exactStreamOpen: true }); }
    catch (e:any) { return {text: e.name + ":" + e.kind + ":" + e.code + ":" + e.message}; }
    return {text: "sent"};
  }
  if (op === "stream-open-uncaught") return fetch("wss://example.test/events", { exactStream: () => ({text: ""}), exactStreamOpen: true });
  if (op === "stream-open-sse" || op === "stream-open-bytes" || op === "stream-open-error" || op === "stream-open-error-optin") {
    const isErr = op === "stream-open-error";
    const checkImmutable = (h: any) => {
      const checks: string[] = [];
      for (const fn of ["set", "append", "delete"]) {
        try { if (fn === "delete") h.delete("x"); else h[fn]("x", "1"); checks.push(fn + ":ok"); }
        catch (e: any) { checks.push(fn + ":" + e.name); }
      }
      return checks.join(",");
    };
    return fetch(value, {
      ...(isErr ? {} : { exactStreamOpen: true }),
      exactStream: (e: any) => {
        if (e.type === "open" && e.headers !== undefined) {
          return {text: `head ${e.status} sid=${e.headers.get("Mcp-Session-Id")} dup=${e.headers.get("x-dup")} cookie=${e.headers.get("set-cookie")} imm=${checkImmutable(e.headers)}`};
        }
        if (e.type === "open") return {text: `server-open ${e.data} id=${e.lastEventId} hasHeaders=${e.headers !== undefined}`};
        if (e.type === "message") return {text: typeof e.data === "string" ? `msg ${e.data}` : `bytes ${e.data.byteLength}`};
        if (e.type === "error") {
          const hdr = e.headers ? `www=${e.headers.get("WWW-Authenticate")} sid=${e.headers.get("mcp-session-id")} cookie=${e.headers.get("set-cookie")} imm=${checkImmutable(e.headers)}` : "no-headers";
          return {text: `err ${e.kind} ${e.status ?? ""} ${hdr} body=${e.data ?? ""}`};
        }
        return {text: e.type};
      }
    } as any);
  }
  if (op === "own-uncaught") throw new TypeError("the source's own");
  // The source's own error, and an option of a fetch that is no stream, are never marked.
  if (op === "own-error") {
    try { await fetch("https://example.test/a", { exactTimeout: 0 }); }
    catch (e:any) { return {text: e.name + ":" + e.kind + ":" + e.code + ":" + e.message}; }
    return {text: "sent"};
  }
  if (op === "write-slow") {
    await storage.fs.writeFile(storage.fs.directories.data + "/slow.jpg", bytes(value));
    return {text: "wrote " + value};
  }
  // A long read (files F18: a folder's preview walking its tree), one
  // storage step after another in one answer.
  if (op === "walk") {
    let steps = 0;
    for (let i = 0; i < 24; i++) { await storage.fs.readdir(storage.fs.directories.data); steps++; }
    return {text: value + ":" + steps};
  }
  // An independent read, on no chain (minesweeper F10).
  if (op === "peek") {
    try { return {text: value + ":" + String.fromCharCode(...new Uint8Array(await storage.fs.readFile(storage.fs.directories.data + "/note")))}; }
    catch (_) { return {text: value + ":empty"}; }
  }
  // Each write of `value` from one buffer refilled after the call, behind an operation in flight: the file holds
  // what was passed. (Returns each file's contents, joined.)
  if (op === "reused-buffer") {
    const data = storage.fs.directories.data, buffer = bytes(value), view = new Uint8Array(buffer.buffer, 1);
    const writes = [storage.fs.mkdir(data + "/reused"),
      storage.fs.writeFile(data + "/reused/write", buffer),
      storage.fs.atomicWriteFile(data + "/reused/atomic", view),
      storage.fs.appendFile(data + "/reused/append", buffer.buffer)];
    buffer.fill(63);
    await Promise.all(writes);
    const read = async (name: string) => String.fromCharCode(...new Uint8Array(await storage.fs.readFile(data + "/reused/" + name)));
    return {text:[await read("write"), await read("atomic"), await read("append")].join(",")};
  }
  if (op === "read-at") return {text:String.fromCharCode(...new Uint8Array(await storage.fs.readFile(storage.fs.directories.data + "/" + value)))};
  if (op === "read-size") {
    try { return {text:String((await storage.fs.readFile(value)).byteLength)}; }
    catch (error:any) { return {text:error.message}; }
  }
  if (op === "read") return {text:String.fromCharCode(...new Uint8Array(await storage.fs.readFile(path)))};
  if (op === "refused") {
    try { await storage.fs.writeFile("app:/cache/no", new Uint8Array([1])); }
    catch (e) { return {text:"denied"}; }
    return {text:"leaked"};
  }
  // A connection kept open across answers, and its close (native_storage.rs).
  if (op === "hold") {
    try { held = await storage.sqlite.open("app:/data/notes.db"); }
    catch (e:any) { return {text:e.message}; }
    return {text:"held"};
  }
  if (op === "release") { await held?.close(); held = null; return {text:"released"}; }
  if (op === "sqlite-refused") {
    try { await storage.sqlite.open("app:/data/notes-bob.db"); }
    catch (e:any) { return {text:e.code + " " + e.message}; }
    return {text:"leaked"};
  }
  if (op === "bake") {
    try { await storage.fs.readFile(path); }
    catch (e:any) { return {text:e.kind + ":" + e.code + ":" + e.message}; }
    return {text:"read at bake"};
  }
  if (op === "fetch") {
    await storage.fs.atomicWriteFile(path + value, new Uint8Array([1]));
    const response = await fetch("https://example.test/" + value);
    const text = await response.text();
    await storage.fs.atomicWriteFile(path + value, new Uint8Array([2]));
    store.set("session", value);
    return {text:value + ":" + text};
  }
  const db = await storage.sqlite.open("app:/data/notes.db");
  try {
    await db.execute("CREATE TABLE IF NOT EXISTS notes (body TEXT UNIQUE)");
    if (op === "add") {
      const insert = await db.prepare("INSERT INTO notes VALUES (?)");
      try { await insert.execute([value]); } finally { await insert.close(); }
    }
    if (op === "rollback") {
      try { await db.transaction([{sql:"INSERT INTO notes VALUES (?)",params:[value]}, {sql:"INSERT INTO notes VALUES (?)",params:[value]}]); }
      catch (_) { /* verify the rolled-back value is absent below */ }
    }
    if (op === "types") {
      const rows = await db.query("SELECT ?, ?, ?, ?", [9223372036854775807n, -9223372036854775808n, 1.25, new Uint8Array([0,255])]);
      const [max,min,real,blob]=rows.rows[0];
      if(typeof max!=="bigint"||typeof min!=="bigint"||!(blob instanceof Uint8Array))throw new Error("SQL value types changed");
      return {text:[max,min,real,Array.from(blob).join(",")].join("/")};
    }
    if (op === "sql-batch-refused") {
      try { await db.transaction([{sql:"CREATE TABLE IF NOT EXISTS a (x)"}, {sql:"PRAGMA foreign_keys=OFF"}]); return {text:"allowed"}; }
      catch(e:any) { return {text:e.message}; }
    }
    if (op === "sql-batch-long") {
      const sql = "INSERT INTO missing VALUES ('" + "\u{1F600}".repeat(200) + "')";
      try { await db.transaction([{sql}]); return {text:"allowed"}; } catch(e:any) { return {text:e.message}; }
    }
    // What the app wrote (a comment, a literal, a name SQLite repeats) never
    // decides a failure's code.
    if (op === "sql-busy") {
      try { await db.transaction([{sql: "INSERT INTO notes VALUES ('held')"}]); return {text: "allowed"}; }
      catch (e:any) { return {text: e.code + " " + e.message}; }
    }
    if (op === "sql-code-words") {
      const words = "busy, database is locked, denied: ";
      const codes: string[] = [];
      await db.execute("CREATE TABLE IF NOT EXISTS words(w TEXT NOT NULL UNIQUE)");
      for (const run of [
        () => db.transaction([{sql: `PRAGMA foreign_keys=OFF /* ${words} */`}]),
        () => db.transaction([{sql: "INSERT INTO words VALUES (?)", params: [words]}, {sql: `INSERT INTO words VALUES ('${words}')`}]),
        () => db.transaction([{sql: 'INSERT INTO "busy" VALUES (1)'}]),
        () => db.execute('INSERT INTO "database is locked" VALUES (1)'),
      ]) {
        try { await run(); codes.push("allowed"); } catch (e:any) { codes.push(e.code); }
      }
      return {text: codes.join("/")};
    }
    if (op === "sql-vacuum-refused") {
      const said: string[] = [];
      for (const run of [() => db.execute("VACUUM INTO 'copy.db'"), () => db.query("SELECT * FROM pragma_foreign_keys")]) {
        try { await run(); said.push("allowed"); } catch(e:any) { said.push(e.message); }
      }
      return {text:said.join("\n")};
    }
    // A migration's rebuild of a table other rows reference, as Drizzle
    // writes it, in a `foreignKeys: "check"` batch (docs/reference.md).
    if (op === "sql-migration") {
      const said: string[] = [];
      // SQLite names one mismatched child; which one differs between versions.
      const said_ = (e:any) => e.message.includes('foreign key check failed, the batch is rolled back: foreign key mismatch - "') && e.message.includes('referencing "fk_t"') ? "mismatch"
        : e.message.includes("foreign key check failed") ? e.message.slice(e.message.indexOf("foreign key check failed"))
        : e.message.includes("not authorized: PRAGMA foreign_keys: ") && e.message.includes('foreignKeys: "check"') ? "refused"
        : e.message.includes("FOREIGN KEY constraint failed") ? "enforced"
        : e.message.includes("statement 2 of 2 (INSERT INTO missing VALUES (1)): ") ? "failed"
        : e.message.includes("no such table: main.fk_lone") ? "unwritable" : e.message;
      const run = async (sql: string[], options?: {foreignKeys: "check"}) => {
        try { await db.transaction(sql.map(sql => ({sql})), options); said.push("ok"); } catch (e:any) { said.push(said_(e)); }
      };
      const children = async () => {
        const of = (t:string) => `(SELECT group_concat(id || ':' || ifnull(p, 'null')) FROM ${t})`;
        said.push((await db.query(`SELECT ${of("fk_plain")}, ${of("fk_gone")}, ${of("fk_nulled")}, ${of("fk_strict")}`)).rows[0].map(String).join(","));
      };
      await db.transaction(["DROP TABLE IF EXISTS fk_gc", "DROP TABLE IF EXISTS fk_gp", "DROP TABLE IF EXISTS fk_bp", "DROP TABLE IF EXISTS fk_orphaned", "DROP TABLE IF EXISTS fk_lone", "DROP TABLE IF EXISTS fk_plain", "DROP TABLE IF EXISTS fk_gone", "DROP TABLE IF EXISTS fk_nulled", "DROP TABLE IF EXISTS fk_strict", "DROP TABLE IF EXISTS fk_t",
        "CREATE TABLE fk_t(id INTEGER PRIMARY KEY, name TEXT)",
        "CREATE TABLE fk_plain(id INTEGER PRIMARY KEY, p INTEGER REFERENCES fk_t(id))",
        "CREATE TABLE fk_gone(id INTEGER PRIMARY KEY, p INTEGER REFERENCES fk_t(id) ON DELETE CASCADE)",
        "CREATE TABLE fk_nulled(id INTEGER PRIMARY KEY, p INTEGER REFERENCES fk_t(id) ON DELETE SET NULL)",
        "CREATE TABLE fk_strict(id INTEGER PRIMARY KEY, p INTEGER NOT NULL REFERENCES fk_t(id) ON DELETE SET NULL)",
        "INSERT INTO fk_t VALUES (1, 'a'), (2, 'b')", "INSERT INTO fk_plain VALUES (10, 1)", "INSERT INTO fk_gone VALUES (20, 1)",
        "INSERT INTO fk_nulled VALUES (30, 1)", "INSERT INTO fk_strict VALUES (40, 2)"].map(sql => ({sql})));
      const drizzle = (where: string) => ["PRAGMA foreign_keys=OFF",
        "CREATE TABLE `__new_fk_t` (\n\t`id` integer PRIMARY KEY,\n\t`name` text,\n\t`extra` text\n)",
        "INSERT INTO `__new_fk_t`(\"id\", \"name\") SELECT \"id\", \"name\" FROM `fk_t`" + where,
        "DROP TABLE `fk_t`", "ALTER TABLE `__new_fk_t` RENAME TO `fk_t`", "PRAGMA foreign_keys=ON"];
      const orphan = () => run(["INSERT INTO fk_plain VALUES (99, 99)"]);
      await run(drizzle(""), {foreignKeys: "check"});
      await children();
      await orphan();
      await run(drizzle(" WHERE id = 2"), {foreignKeys: "check"});
      await children();
      await orphan();
      await run(drizzle(""));
      // A failing statement; a parent made again without a key its children
      // can name; a parent no row names, dropped for good: the check passes,
      // and its child table refuses every write.
      await run(["PRAGMA foreign_keys=OFF", "INSERT INTO missing VALUES (1)"], {foreignKeys: "check"});
      await orphan();
      await run(["CREATE TABLE __m(id INTEGER, name TEXT)", "INSERT INTO __m SELECT id, name FROM fk_t", "DROP TABLE fk_t", "ALTER TABLE __m RENAME TO fk_t"], {foreignKeys: "check"});
      await orphan();
      await run(["CREATE TABLE fk_lone(id INTEGER PRIMARY KEY)", "CREATE TABLE fk_orphaned(p INTEGER REFERENCES fk_lone(id))"]);
      await run(["DROP TABLE fk_lone"], {foreignKeys: "check"});
      try { await db.execute("INSERT INTO fk_orphaned VALUES (NULL)"); said.push("written"); } catch (e:any) { said.push(said_(e)); }
      // Temporary tables are checked too.
      await run(["CREATE TEMP TABLE fk_tp(id INTEGER PRIMARY KEY)", "CREATE TEMP TABLE fk_tc(pid INTEGER REFERENCES fk_tp(id))", "INSERT INTO fk_tc VALUES (1)"], {foreignKeys: "check"});
      // More orphans than a query may return: three named, the rest counted.
      const long = "fk_" + "x".repeat(1000), row = (id:number) => `${long} row ${id} (references fk_bp)`;
      try {
        await db.transaction(["CREATE TABLE fk_bp(id INTEGER PRIMARY KEY)", `CREATE TABLE ${long}(pid INTEGER REFERENCES fk_bp(id))`,
          `WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 100001) INSERT INTO ${long} SELECT x FROM n`].map(sql => ({sql})), {foreignKeys: "check"});
        said.push("ok");
      } catch (e:any) {
        said.push(e.message.endsWith(`foreign key check failed, the batch is rolled back: 100001 foreign-key violations: ${row(1)}, ${row(2)}, ${row(3)}, and 99998 more`) ? "counted" : e.message);
      }
      // Absent options, however spelt, enforce; anything but foreignKeys: "check" is
      // refused as a storage error whose code is never read from its words.
      for (const options of [null, undefined, {}]) await run(["INSERT INTO fk_plain VALUES (99, 99)"], options as any);
      for (const options of [{busy: true}, {foreignKey: "check"}, "check", {foreignKeys: "off"}]) {
        try { await db.transaction([{sql: "INSERT INTO fk_plain VALUES (99, 99)"}], options as any); said.push("ok"); }
        catch (e:any) { said.push(`${e.name}/${e.kind}/${e.code}/${e.message}`); }
      }
      // The rows a failed check names: a rowid past 2^53 beside a small one, a
      // WITHOUT ROWID table's row, names ordered by code point, and tables whose
      // names are busy words (the code stays failed).
      const named = async (sql: string[]) => {
        try { await db.transaction(sql.map(sql => ({sql})), {foreignKeys: "check"}); said.push("ok"); }
        catch (e:any) { said.push(`${e.code}/${e.message.slice(e.message.indexOf("foreign key check failed"))}`); }
      };
      await named(["CREATE TABLE fk_big(id INTEGER PRIMARY KEY, pid INTEGER REFERENCES fk_t(id))", "INSERT INTO fk_big VALUES (1, 99), (9007199254740993, 99)"]);
      await named(["CREATE TABLE fk_wr(k INTEGER PRIMARY KEY, pid INTEGER REFERENCES fk_t(id)) WITHOUT ROWID", "INSERT INTO fk_wr VALUES (1, 99)"]);
      await named(["fk_\u{E000}1", "fk_\u{E000}2", "fk_\u{E000}3", "fk_\u{1F600}"].flatMap(t => [`CREATE TABLE "${t}"(pid INTEGER REFERENCES fk_t(id))`, `INSERT INTO "${t}" VALUES (99)`]));
      await named(["busy", "database is locked"].flatMap(t => [`CREATE TABLE "${t}"(pid INTEGER REFERENCES fk_t(id))`, `INSERT INTO "${t}" VALUES (99)`]));
      // One row with two broken references is two violations.
      await named(["CREATE TABLE fk_q(id INTEGER PRIMARY KEY)", "CREATE TABLE fk_two(id INTEGER PRIMARY KEY, p INTEGER REFERENCES fk_t(id), q INTEGER REFERENCES fk_q(id))", "INSERT INTO fk_two VALUES (1, 99, 99)"]);
      // `foreignKeys` read as every host reads it: a class's getter and an
      // inherited property take the mode (the cascading child keeps its row,
      // with no PRAGMA lines in the batch); a function is refused alike.
      class MigrationOptions { get foreignKeys(): "check" { return "check"; } }
      for (const options of [new MigrationOptions(), Object.create({foreignKeys: "check"})]) {
        await db.transaction(["DROP TABLE IF EXISTS fk_gc", "DROP TABLE IF EXISTS fk_gp", "CREATE TABLE fk_gp(id INTEGER PRIMARY KEY)",
          "CREATE TABLE fk_gc(id INTEGER PRIMARY KEY, p INTEGER REFERENCES fk_gp(id) ON DELETE CASCADE)", "INSERT INTO fk_gp VALUES (1)", "INSERT INTO fk_gc VALUES (5, 1)"].map(sql => ({sql})));
        await db.transaction(["CREATE TABLE __new_gp(id INTEGER PRIMARY KEY, extra TEXT)", "INSERT INTO __new_gp(id) SELECT id FROM fk_gp", "DROP TABLE fk_gp", "ALTER TABLE __new_gp RENAME TO fk_gp"].map(sql => ({sql})), options);
        said.push((await db.query("SELECT COUNT(*) FROM fk_gc")).rows[0][0] === 1n ? "kept" : "lost");
      }
      // Read at the call, not when the queue reaches it: with a call in
      // flight, a change to the options or the batch after the call runs nothing.
      for (const change of ["options", "batch"]) {
        await db.transaction(["DROP TABLE IF EXISTS fk_gc", "DROP TABLE IF EXISTS fk_gp", "CREATE TABLE fk_gp(id INTEGER PRIMARY KEY)",
          "CREATE TABLE fk_gc(id INTEGER PRIMARY KEY, p INTEGER REFERENCES fk_gp(id) ON DELETE CASCADE)", "INSERT INTO fk_gp VALUES (1)", "INSERT INTO fk_gc VALUES (5, 1)"].map(sql => ({sql})));
        const options: any = {foreignKeys: "check"};
        const batch = ["CREATE TABLE __new_gp(id INTEGER PRIMARY KEY, extra TEXT)", "INSERT INTO __new_gp(id) SELECT id FROM fk_gp", "DROP TABLE fk_gp", "ALTER TABLE __new_gp RENAME TO fk_gp"].map(sql => ({sql}));
        const inflight = db.query("SELECT 1");
        const done = db.transaction(batch, options);
        if (change === "options") options.foreignKeys = undefined;
        else { batch.push({sql: "DELETE FROM fk_gc"}); batch[0].sql = "SELECT nothing"; }
        await inflight;
        const ran = await done.then(() => true, () => false);
        said.push(ran && (await db.query("SELECT COUNT(*) FROM fk_gc")).rows[0][0] === 1n ? "kept" : "lost");
      }
      // Each entry's params are read once; options are keys, whatever their
      // names (`__proto__` from JSON, `constructor`), and a record with no
      // prototype is options like any other.
      let asked = 0;
      await db.transaction(["DROP TABLE IF EXISTS fk_n", "CREATE TABLE fk_n(v)"].map(sql => ({sql})));
      await db.transaction([{sql: "INSERT INTO fk_n VALUES (?)", get params() { return [++asked]; }} as any]);
      said.push(`${asked}/${(await db.query("SELECT v FROM fk_n")).rows.map(r => String(r[0])).join(",")}`);
      for (const options of [JSON.parse('{"__proto__": true}'), {constructor: 1}]) {
        try { await db.transaction([{sql: "INSERT INTO fk_plain VALUES (99, 99)"}], options); said.push("ok"); }
        catch (e:any) { said.push(`${e.code}/${e.message}`); }
      }
      const bare = Object.create(null);
      bare.foreignKeys = "check";
      await db.transaction(["DROP TABLE IF EXISTS fk_gc", "DROP TABLE IF EXISTS fk_gp", "CREATE TABLE fk_gp(id INTEGER PRIMARY KEY)",
        "CREATE TABLE fk_gc(id INTEGER PRIMARY KEY, p INTEGER REFERENCES fk_gp(id) ON DELETE CASCADE)", "INSERT INTO fk_gp VALUES (1)", "INSERT INTO fk_gc VALUES (5, 1)"].map(sql => ({sql})));
      await db.transaction(["CREATE TABLE __new_gp(id INTEGER PRIMARY KEY, extra TEXT)", "INSERT INTO __new_gp(id) SELECT id FROM fk_gp", "DROP TABLE fk_gp", "ALTER TABLE __new_gp RENAME TO fk_gp"].map(sql => ({sql})), bare);
      said.push((await db.query("SELECT COUNT(*) FROM fk_gc")).rows[0][0] === 1n ? "kept" : "lost");
      for (const options of [{foreignKeys: () => "check"}, {other: () => 1}, () => 1]) {
        try { await db.transaction([{sql: "INSERT INTO fk_plain VALUES (99, 99)"}], options as any); said.push("ok"); }
        catch (e:any) { said.push(`${e.code}/${e.message}`); }
      }
      return {text: said.join("|")};
    }
    if (op === "sql-refusals") {
      const kinds=[];
      for(const sql of ["INSERT INTO notes VALUES ('write from query')", "ATTACH DATABASE '/tmp/escape' AS other", "PRAGMA writable_schema=ON", "SELECT 1; SELECT 2"]) {
        try { await db.query(sql); kinds.push("allowed"); } catch(e:any) { kinds.push(e.kind); }
      }
      return {text:kinds.join("/")};
    }
    const rows = await db.query("SELECT body FROM notes ORDER BY body");
    return {text: rows.rows.map(row=>String(row[0])).join(",")};
  } finally { await db.close(); }
}
(globalThis as any).exact = {abi:1, appId, grants, answer};
