//! Web direct-function, shared-table, safety, recovery, and compiler tests (LLP 1279 D1, D4).
use super::*;

#[test]
fn web_direct_functions_run_survive_memory_grow_and_refuse_mismatched_wasm_on_open() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("direct-web");
    let contract = r#"type Order = { price: number, quantity: number, active: bool, name: string }
type Summary = { total: number, matched: number }
component App:
  state cart: Order[] = [
    Order(price=12.5, quantity=2, active=true, name="coffee"),
    Order(price=18.0, quantity=3, active=true, name="beans"),
  ]
  resource summary = scoreCatalog(10) as shape Summary
  resource total = sumScreen(cart, 10) as shape number
  view:
    text `${summary.total} ${total}`
"#;
    let app_rs = r#"use exact_app::{Error, Rows, Table};
use exact_types::{Order, Summary};

#[derive(Default)]
struct Orders;
exact_app::export!(Orders: sumScreen; best, boom, checkBool);

impl Orders {
    async fn sum_screen(&self, orders: Table<Order>, min_price: f64) -> Result<f64, Error> {
        Ok(orders.rows(|rows| {
            rows.iter()
                .filter(|r| r.active() && r.price() >= min_price)
                .map(|r| r.price() * r.quantity())
                .sum::<f64>()
        }))
    }
}

fn best(orders: Rows<'_, Order>, min_price: f64) -> Summary {
    let (mut total, mut matched) = (0.0, 0.0);
    for row in orders {
        if row.active() && row.price() >= min_price {
            total += row.price() * row.quantity();
            matched += 1.0;
        }
    }
    Summary { total, matched }
}

fn boom() -> f64 {
    panic!("simulated wasm panic");
}

fn checkBool(flag: bool) -> bool {
    flag
}
"#;
    let app_ts = r#"import { best, boom, checkBool } from "exact:app";
import { table } from "exact:table";

const catalog = table.Order([
  { price: 12.5, quantity: 2, active: true, name: "coffee" },
  { price: 4.0, quantity: 5, active: true, name: "tea" },
  { price: 18.0, quantity: 3, active: true, name: "beans" },
]);

export function scoreCatalog(minPrice: number) {
  return checkBool(true) ? best(catalog, minPrice) : { total: boom(), matched: 0 };
}
"#;
    write_app(&app, SIMPLE_MANIFEST, contract, Some(app_rs), Some(app_ts));
    let out = temp.path().join("out");
    let built = crate::build(&Build {
        app,
        out: out.clone(),
        development: true,
        fragment: None,
    });
    assert_eq!(built.verdict, Verdict::Pass, "{built:?}");

    let assets = out.join("assets");
    let find = |prefix: &str, suffix: &str| {
        fs::read_dir(&assets)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| {
                let n = p.file_name().unwrap().to_str().unwrap();
                n.starts_with(prefix) && n.ends_with(suffix)
            })
            .unwrap()
    };
    let wasm = find("app.", ".wasm");
    let direct_rt = find("exact-direct-rt.", ".mjs");
    let direct_entry = find("exact-direct.", ".mjs");

    let script = format!(
        r#"
import {{ readFileSync }} from 'node:fs';
import {{ pathToFileURL }} from 'node:url';
const wasmBytes = readFileSync({wasm_path});
globalThis.fetch = async () => new Response(wasmBytes, {{ status: 200, headers: {{ 'Content-Type': 'application/wasm' }} }});
const {{ openDirect }} = await import(pathToFileURL({direct_rt_path}).href);
const direct = await import(pathToFileURL({direct_path}).href);
const t = direct.table.Order([
  {{ price: 12.5, quantity: 2, active: true, name: 'coffee' }},
  {{ price: 18.0, quantity: 3, active: true, name: 'beans' }},
]);
// 2.1: length & get on Web table handles.
if (t.length !== 2) throw new Error('bad length: ' + t.length);
const r0 = t.get(0);
if (r0.price !== 12.5 || r0.quantity !== 2 || r0.active !== true || r0.name !== 'coffee') {{
  throw new Error('bad row 0: ' + JSON.stringify(r0));
}}
let oob = false;
try {{ t.get(2); }} catch (e) {{ oob = e instanceof RangeError; }}
if (!oob) throw new Error('expected RangeError on out-of-bounds get');

const first = direct.best(t, 10);
if (first.total !== 79 || first.matched !== 2) throw new Error('unexpected first: ' + JSON.stringify(first));

// 2.7: finite number, strict bool, exact arity.
let badNum = false;
try {{ direct.best(t, Number.NaN); }} catch (e) {{ badNum = /finite/.test(e.message); }}
let badBool = false;
try {{ direct.checkBool('hi'); }} catch (e) {{ badBool = /boolean/.test(e.message); }}
let badArity = false;
try {{ direct.best(t, 10, 999); }} catch (e) {{ badArity = /expects 2 arguments, got 3/.test(e.message); }}
if (!badNum || !badBool || !badArity) throw new Error('validation failed: ' + [badNum, badBool, badArity]);

// 5.1: panic traps Wasm, then next call re-opens while pre-trap handle says to make it again.
let trapped = false;
try {{ direct.boom(); }} catch (e) {{ trapped = /trapped/.test(e.message); }}
let staleCall = '';
try {{ direct.best(t, 10); }} catch (e) {{ staleCall = e.message; }}
let staleGet = '';
try {{ t.get(0); }} catch (e) {{ staleGet = e.message; }}
const tFresh = direct.table.Order([{{ price: 12.5, quantity: 2, active: true, name: 'coffee' }}]);
const afterTrap = direct.best(tFresh, 10);
if (!trapped || !staleCall.includes('make the table again') || !staleGet.includes('make the table again') || afterTrap.total !== 25) {{
  throw new Error('trap recovery failed: ' + JSON.stringify({{ trapped, staleCall, staleGet, afterTrap }}));
}}

const mod = new WebAssembly.Module(wasmBytes);
const d = openDirect(mod, []);
const bestInfo = d.exports.find((e) => e.function && e.name === 'best');
d.close();

let missingErr = '';
try {{ openDirect(mod, [['absent', bestInfo.digest]]); }} catch (e) {{ missingErr = e.message; }}
if (missingErr !== 'app.ts imports direct function `absent`, which app.rs does not offer.') {{
  throw new Error('wrong missing sentence: ' + missingErr);
}}

let mismatchErr = '';
try {{ openDirect(mod, [['best', 'wrong-digest']]); }} catch (e) {{ mismatchErr = e.message; }}
if (mismatchErr !== 'app.ts imports direct function `best` with other types than app.rs offers.') {{
  throw new Error('wrong mismatch sentence: ' + mismatchErr);
}}

// 1.2 & 1.3: single-pass getter snapshot + WeakMap handle isolation (no cross-instance / Proxy leak).
const d2 = openDirect(mod, [['best', bestInfo.digest]]);
const d3 = openDirect(mod, [['best', bestInfo.digest]]);
const directSrc = readFileSync({direct_path}, 'utf8');
const m = directSrc.match(/makeTable\((\d+),(\d+),(\d+),(\d+),(\[[^\]]+(?:\],\[[^\]]+)*\]\])/);
const cols = JSON.parse(m[5].replace(/'/g, '"'));
let reads = 0;
const trickyRow = {{
  price: 12.5, quantity: 2, active: true,
  get name() {{ reads++; d2.memory.grow(1); return reads === 1 ? 'ok' : '\u00ff\u00ff\u00ff'; }},
}};
const t2 = d2.makeTable(Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4]), cols, [trickyRow]);
if (reads !== 1 || t2.get(0).name !== 'ok') throw new Error('expected single-pass getter read, got ' + reads);
const bound = d2.bind('best', [['T', Number(m[1]), Number(m[2])], ['N']], {{ size: 16, fields: [['total', 'N', 0], ['matched', 'N', 8]] }});
const bound3 = d3.bind('best', [['T', Number(m[1]), Number(m[2])], ['N']], {{ size: 16, fields: [['total', 'N', 0], ['matched', 'N', 8]] }});
let crossErr = false;
try {{ bound3(t2, 10); }} catch (e) {{ crossErr = /live table handle/.test(e.message); }}
let proxySaw = 0;
const spy = new Proxy({{}}, {{ get(_t, _k) {{ proxySaw++; return undefined; }} }});
let proxyErr = false;
try {{ bound(spy, 10); }} catch (e) {{ proxyErr = /live table handle/.test(e.message); }}
if (!crossErr || !proxyErr || proxySaw !== 0) throw new Error('handle isolation failed: ' + [crossErr, proxyErr, proxySaw]);

// 1.2: Proxy mutating length 2 -> 1 uses the single snapshotted length, fractional length throws
// RangeError, and oversized string pool fails in Pass 1 with RangeError.
let lenCalls = 0;
const shifting = new Proxy([{{ price: 1, quantity: 1, active: true, name: 'a' }}, {{ price: 2, quantity: 1, active: true, name: 'b' }}], {{
  get(t, k, r) {{ return k === 'length' ? (++lenCalls === 1 ? 2 : 1) : Reflect.get(t, k, r); }},
}});
const shifted = d2.makeTable(Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4]), cols, shifting);
if (lenCalls !== 1 || shifted.length !== 2 || shifted.get(1).name !== 'b') {{
  throw new Error('length read more than once: ' + [lenCalls, shifted.length]);
}}
const frac = new Proxy([], {{ get(t, k, r) {{ return k === 'length' ? 0.5 : Reflect.get(t, k, r); }} }});
let fracRange = false;
try {{ d2.makeTable(Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4]), cols, frac); }} catch (e) {{ fracRange = e instanceof RangeError; }}
const bigStr = 'x'.repeat(1024 * 1024);
let strRange = false;
try {{
  d2.makeTable(Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4]), cols, Array.from({{ length: 17 }}, () => ({{ price: 1, quantity: 1, active: true, name: bigStr }})));
}} catch (e) {{ strRange = e instanceof RangeError; }}
if (!fracRange || !strRange) throw new Error('expected RangeError: ' + [fracRange, strRange]);

// 1.4: bind() after a Wasm trap reopens the instance instead of crashing on null.exports.
const boomBound = d2.bind('boom', [], 'N');
let trapped2 = false;
try {{ boomBound(); }} catch (e) {{ trapped2 = /trapped/.test(e.message); }}
const rebound = d2.bind('best', [['T', Number(m[1]), Number(m[2])], ['N']], {{ size: 16, fields: [['total', 'N', 0], ['matched', 'N', 8]] }});
const freshAfterTrap = d2.makeTable(Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4]), cols, [{{ price: 15, quantity: 2, active: true, name: 'ok' }}]);
const resAfterTrap = rebound(freshAfterTrap, 10);
if (!trapped2 || resAfterTrap.total !== 30 || resAfterTrap.matched !== 1) {{
  throw new Error('post-trap bind failed: ' + JSON.stringify({{ trapped2, resAfterTrap }}));
}}

// Grow Wasm memory to detach old ArrayBuffer and verify calls still succeed.
const oldBuf = d2.memory.buffer;
d2.memory.grow(4);
if (oldBuf.byteLength !== 0) throw new Error('expected old buffer to detach on memory.grow');
const after = bound(freshAfterTrap, 10);
if (after.total !== 30 || after.matched !== 1) throw new Error('unexpected after grow: ' + JSON.stringify(after));
d2.close();
d3.close();
console.log('WEB_DIRECT_OK');
"#,
        wasm_path = serde_json::to_string(&wasm.to_string_lossy().as_ref()).unwrap(),
        direct_rt_path = serde_json::to_string(&direct_rt.to_string_lossy().as_ref()).unwrap(),
        direct_path = serde_json::to_string(&direct_entry.to_string_lossy().as_ref()).unwrap(),
    );
    let output = crate::tests::run_js(&script);
    assert_eq!(String::from_utf8_lossy(&output).trim(), "WEB_DIRECT_OK");
}

#[test]
fn web_direct_refusals_and_account_factory() {
    let contract = r#"
type Order = { price: number }
component App:
  resource n = score() as shape number
  view:
    text `${n}`
"#;
    let rs_no_direct = r#"use exact_app::Error;
#[derive(Default)]
struct S;
exact_app::export!(S: other);
impl S {
    async fn other(&self) -> Result<(), Error> {
        Ok(())
    }
}
"#;
    let rs_with_direct = r#"use exact_app::Rows;
use exact_types::Order;
exact_app::export!(direct: sum);
fn sum(rows: Rows<'_, Order>) -> f64 { rows.iter().map(|r| r.price()).sum() }
"#;

    // 2.7: exact:table without direct functions refused with exact shared sentence.
    let t1 = tempfile::tempdir().unwrap();
    let app1 = t1.path().join("app");
    write_app(
        &app1,
        SIMPLE_MANIFEST,
        contract,
        Some(rs_no_direct),
        Some("import { table } from \"exact:table\";\nexport function score() { return table.Order([]).length; }\n"),
    );
    let built = crate::build(&Build {
        app: app1,
        out: t1.path().join("out"),
        development: true,
        fragment: None,
    });
    assert_eq!(built.verdict, Verdict::Findings, "{built:?}");
    let msg = first_message(&built.findings);
    assert!(
        msg.contains(exact_js_api::direct::NO_DIRECT_TABLE_REFUSAL),
        "{msg}"
    );

    // 6.4: top-level side effect inside table.Order(evil()) refused.
    let t2 = tempfile::tempdir().unwrap();
    let app2 = t2.path().join("app");
    write_app(
        &app2,
        SIMPLE_MANIFEST,
        contract,
        Some(rs_with_direct),
        Some("import { sum } from \"exact:app\";\nimport { table } from \"exact:table\";\nfunction evil() { return []; }\nconst bad = table.Order(evil());\nexport function score() { return sum(bad); }\n"),
    );
    let built = crate::build(&Build {
        app: app2,
        out: t2.path().join("out"),
        development: true,
        fragment: None,
    });
    assert_eq!(built.verdict, Verdict::Findings, "{built:?}");
    let msg = first_message(&built.findings);
    assert!(msg.contains("top-level"), "{msg}");

    // 2.7: top-level table.Order(Array.from(...)) is refused (literal array only at top level).
    let t2b = tempfile::tempdir().unwrap();
    let app2b = t2b.path().join("app");
    write_app(
        &app2b,
        SIMPLE_MANIFEST,
        contract,
        Some(rs_with_direct),
        Some("import { sum } from \"exact:app\";\nimport { table } from \"exact:table\";\nconst bad = table.Order(Array.from({ length: 1 }, () => ({ price: 1 })));\nexport function score() { return sum(bad); }\n"),
    );
    let built = crate::build(&Build {
        app: app2b,
        out: t2b.path().join("out"),
        development: true,
        fragment: None,
    });
    assert_eq!(built.verdict, Verdict::Findings, "{built:?}");
    let msg = first_message(&built.findings);
    assert!(msg.contains("literal array"), "{msg}");

    // 2.5: referencing `__exactDirect` is forbidden by FORBIDDEN_GLOBALS.
    let t2c = tempfile::tempdir().unwrap();
    let app2c = t2c.path().join("app");
    write_app(
        &app2c,
        SIMPLE_MANIFEST,
        contract,
        Some(rs_with_direct),
        Some("import { sum } from \"exact:app\";\nexport function score() { return (__exactDirect as any).sum() + sum.length; }\n"),
    );
    let built = crate::build(&Build {
        app: app2c,
        out: t2c.path().join("out"),
        development: true,
        fragment: None,
    });
    assert_eq!(built.verdict, Verdict::Findings, "{built:?}");
    let msg = first_message(&built.findings);
    assert!(msg.contains("__exactDirect"), "{msg}");

    // 6.4: build-time route reading ts_source importing exact:app refused.
    let t3 = tempfile::tempdir().unwrap();
    let app3 = t3.path().join("app");
    let build_route_contract = r#"
type Order = { price: number }
routes nav:
  home "/" render=build
component App:
  resource n = score() as shape number
  view:
    text `${n}`
"#;
    write_app(
        &app3,
        SIMPLE_MANIFEST,
        build_route_contract,
        Some(rs_with_direct),
        Some("import { sum } from \"exact:app\";\nimport { table } from \"exact:table\";\nexport function score() { return sum(table.Order([{ price: 1 }])); }\n"),
    );
    let built = crate::build(&Build {
        app: app3,
        out: t3.path().join("out"),
        development: true,
        fragment: None,
    });
    assert_eq!(built.verdict, Verdict::Findings, "{built:?}");
    let msg = first_message(&built.findings);
    assert!(msg.contains("build time"), "{msg}");

    // 6.4: account-guarded app (factory_esm) importing exact:app + exact:table builds cleanly.
    let t4 = tempfile::tempdir().unwrap();
    let app4 = t4.path().join("app");
    let account = include_str!("../tests/auth-cookie/app.contract");
    let declare = "component Notebook:\n";
    let account_contract = format!(
        "type Order = {{ price: number }}\n{}",
        account.replacen(
            declare,
            "component Notebook:\n  resource score = score() as shape number\n",
            1,
        )
    );
    let account_manifest = include_str!("../tests/auth-cookie/app.json");
    write_app(
        &app4,
        account_manifest,
        &account_contract,
        Some(rs_with_direct),
        Some("import { sum } from \"exact:app\";\nimport { table } from \"exact:table\";\nexport function score(): number { return sum(table.Order([{ price: 9 }])); }\n"),
    );
    let out4 = t4.path().join("out");
    let built = crate::build(&Build {
        app: app4,
        out: out4.clone(),
        development: true,
        fragment: None,
    });
    assert_eq!(built.verdict, Verdict::Pass, "{built:?}");
    let app_mjs = fs::read_dir(out4.join("assets"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            let n = p.file_name().unwrap().to_str().unwrap();
            n.starts_with("app.") && n.ends_with(".mjs")
        })
        .unwrap();
    let app_js = fs::read_to_string(&app_mjs).unwrap();
    assert!(
        app_js.starts_with("import * as __exactDirect from \"./exact-direct."),
        "{app_js}"
    );
    // 2.5: private source map for bundled direct output prepends ';' for the injected import line.
    let private_map = fs::read_to_string(out4.join(".private/app-maps.json"));
    if let Ok(text) = private_map {
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        let entry = json.as_object().unwrap().values().next().unwrap();
        let mappings = entry["map"]["mappings"].as_str().unwrap();
        assert!(
            mappings.starts_with(';'),
            "expected leading ';' in {mappings}"
        );
    }

    // 2.4 & 2.5: local/ package + exact:app + exact:table compiles cleanly through bundle_local_esm
    // with separate ambient .d.ts files, and user string containing sentinel is untouched.
    let t5 = tempfile::tempdir().unwrap();
    let app5 = t5.path().join("app");
    fs::create_dir_all(app5.join("modules/one/web")).unwrap();
    fs::write(
        app5.join("modules/one/web/index.mjs"),
        "export async function ping() { return 1; }\nexport async function* ticks() { yield 1; }\n",
    )
    .unwrap();
    fs::write(
        app5.join("modules/one/module.contract"),
        "module:\n  async ping() -> number\n  stream ticks: number latest-value\n",
    )
    .unwrap();
    let local_manifest =
        r#"{"app":{"id":"example.localdirect","name":"LocalDirect"},"packages":["local/one"]}"#;
    let local_contract = r#"
type Order = { price: number }
component App:
  resource n = score() as shape number
  view:
    text `${n}`
"#;
    write_app(
        &app5,
        local_manifest,
        local_contract,
        Some(rs_with_direct),
        Some("import { ping } from \"local/one\";\nimport { sum } from \"exact:app\";\nimport { table } from \"exact:table\";\nexport async function score(): Promise<number> {\n  const tag = \"./__exact_direct_module_spec__!\";\n  return tag.length + (await ping()) + sum(table.Order([{ price: 5 }]));\n}\n"),
    );
    let out5 = t5.path().join("out");
    let built = crate::build(&Build {
        app: app5,
        out: out5.clone(),
        development: true,
        fragment: None,
    });
    assert_eq!(built.verdict, Verdict::Pass, "{built:?}");
    let app5_mjs = fs::read_dir(out5.join("assets"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            let n = p.file_name().unwrap().to_str().unwrap();
            n.starts_with("app.") && n.ends_with(".mjs")
        })
        .unwrap();
    let app5_js = fs::read_to_string(&app5_mjs).unwrap();
    assert!(
        app5_js.starts_with("import * as __exactDirect from \"./exact-direct."),
        "{app5_js}"
    );
    assert!(
        app5_js.contains("./__exact_direct_module_spec__!"),
        "user string literal must not be corrupted by specifier replacement: {app5_js}"
    );
    // 2.5: private source map for bundled direct output prepends ';' for the injected import line.
    let root5 = t5.path().join("app").canonicalize().unwrap();
    let plan5 = contract::compile_path(&root5.join("app.contract")).unwrap();
    let direct5 = exact_library_build::direct::inspect(&root5).unwrap();
    let surface5 = exact_js_ts_build::direct::DirectSurface {
        tables: direct5.tables,
        functions: direct5.functions,
    };
    let mut private_maps = crate::app_data::esm::PrivateMaps::default();
    let (_, mod5) = crate::app_data::esm::prepare_with_direct(
        &root5,
        &root5.join("app.ts"),
        fs::read(root5.join("app.ts")).unwrap(),
        &["score".into()],
        None,
        &plan5,
        &mut |p| p.canonicalize(),
        Some(&mut private_maps),
        Some(crate::app_data::esm::DirectLink {
            surface: &surface5,
            build: Box::new(|_, _| {
                Ok((
                    "exact-direct.0123456789ab.mjs".into(),
                    std::collections::BTreeMap::new(),
                    "assets/app.0123456789ab.wasm".into(),
                ))
            }),
        }),
    )
    .unwrap();
    let mappings = private_maps[&mod5.asset_path]["map"]["mappings"]
        .as_str()
        .unwrap();
    // Two leading ';': line 1 is `import * as __exactDirect`, line 2 is `export function bind(...)`.
    assert!(
        mappings.starts_with(";;"),
        "expected two leading ';' for direct import + bind wrapper in {mappings}"
    );

    // Unused-source + direct app.rs still builds wasm and exact-direct.*.mjs on the web when
    // app.ts imports exact:app; app.c beside app.ts importing exact:app or exact:table is refused.
    let t6 = tempfile::tempdir().unwrap();
    let app6 = t6.path().join("app");
    let contract6 = r#"type Order = { price: number, active: bool }
component App:
  resource total = score() as shape number
  view:
    text `${total}`
"#;
    let rs6 = r#"use exact_app::{Error, Rows};
use exact_types::Order;

#[derive(Default)]
struct Orders;
exact_app::export!(Orders: desktopOnly; best);
impl Orders {
    async fn desktop_only(&self) -> Result<String, Error> {
        Ok(String::new())
    }
}
fn best(orders: Rows<'_, Order>) -> f64 {
    orders.iter().filter(|r| r.active()).map(|r| r.price()).sum()
}
"#;
    let ts6 = r#"import { best } from "exact:app";
import { table } from "exact:table";
export function score(): number {
  return best(table.Order([{ price: 12, active: true }, { price: 5, active: false }]));
}
"#;
    write_app(&app6, SIMPLE_MANIFEST, contract6, Some(rs6), Some(ts6));
    let out6 = t6.path().join("out");
    let built6 = crate::build(&Build {
        app: app6.clone(),
        out: out6.clone(),
        development: true,
        fragment: None,
    });
    assert_eq!(built6.verdict, Verdict::Pass, "{built6:?}");
    let assets6 = out6.join("assets");
    let wasm6 = fs::read_dir(&assets6)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "wasm"))
        .expect("unused-source + direct app.rs must emit wasm");
    let entry6 = fs::read_dir(&assets6)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            let n = p.file_name().unwrap().to_str().unwrap();
            n.starts_with("app.") && n.ends_with(".mjs")
        })
        .unwrap();
    let call6 = format!(
        r#"
import {{ readFileSync }} from 'node:fs';
import {{ pathToFileURL }} from 'node:url';
const wasmBytes = readFileSync({wasm_path});
globalThis.fetch = async () => new Response(wasmBytes, {{ status: 200, headers: {{ 'Content-Type': 'application/wasm' }} }});
const mod = await import(pathToFileURL({entry_path}).href);
console.log(String(mod.score()));
"#,
        wasm_path = serde_json::to_string(&wasm6.to_string_lossy().as_ref()).unwrap(),
        entry_path = serde_json::to_string(&entry6.to_string_lossy().as_ref()).unwrap(),
    );
    assert_eq!(
        String::from_utf8_lossy(&crate::tests::run_js(&call6)).trim(),
        "12"
    );

    // Replacing app.rs with app.c while app.ts imports exact:app is refused naming app.c.
    fs::remove_file(app6.join("app.rs")).unwrap();
    fs::write(
        app6.join("app.c"),
        "EXACT_EXPORT(a, b, c, d, \"desktopOnly\");\n",
    )
    .unwrap();
    let refused6 = crate::build(&Build {
        app: app6,
        out: t6.path().join("out-c"),
        development: true,
        fragment: None,
    });
    assert_eq!(refused6.verdict, Verdict::Findings);
    assert!(
        refused6
            .findings
            .iter()
            .any(|f| f.message.contains("app.c") && f.message.contains("exact:app")),
        "{:?}",
        refused6.findings
    );
}
