use crate::ffi::{
    exact_clipboard_buffer_free, exact_clipboard_plain_text, exact_clipboard_sanitize_html,
    exact_clipboard_sanitize_png, exact_clipboard_status_code, ExactClipboardBuffer,
    ExactClipboardStatus,
};
use crate::*;
use serde_json::Value as Json;

const VECTORS: &str = include_str!("../vectors/sanitize.json");
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

pub(crate) fn make_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32_ieee(&out[4..]).to_be_bytes());
    out
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// A vector's chunk bytes, built with this side's CRC.
fn vector_chunk(chunk: &Json) -> Vec<u8> {
    let kind: [u8; 4] = chunk[0].as_str().unwrap().as_bytes().try_into().unwrap();
    let mut bytes = make_chunk(&kind, &hex(chunk[1].as_str().unwrap()));
    if chunk.get(2).and_then(Json::as_str) == Some("bad-crc") {
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
    }
    bytes
}

fn vector_png(v: &Json) -> Vec<u8> {
    let mut bytes = v["signature"].as_str().map_or(PNG_SIGNATURE.to_vec(), hex);
    for chunk in v["chunks"].as_array().unwrap() {
        bytes.extend(vector_chunk(chunk));
    }
    bytes.extend(hex(v["trailing"].as_str().unwrap_or("")));
    let cut = v["truncate"].as_u64().unwrap_or(0) as usize;
    bytes.truncate(bytes.len() - cut);
    bytes
}

/// The answer a vector expects: the kept chunks after the signature, or an error code.
fn vector_expected(v: &Json) -> Result<Vec<u8>, String> {
    if let Some(code) = v["error"].as_str() {
        return Err(code.into());
    }
    let chunks = v["chunks"].as_array().unwrap();
    let mut out = PNG_SIGNATURE.to_vec();
    for index in v["kept"].as_array().unwrap() {
        out.extend(vector_chunk(&chunks[index.as_u64().unwrap() as usize]));
    }
    Ok(out)
}

/// Every vector the sanitizers disagree with, by name.
fn vector_mismatches(vectors: &Json) -> Vec<String> {
    let mut mismatches = Vec::new();
    for v in vectors["html"].as_array().unwrap() {
        let got = sanitize_html(v["input"].as_str().unwrap()).unwrap();
        if let Some(plain) = v["plain"].as_str() {
            let actual = sanitize::plain_text(&got);
            if actual != plain {
                mismatches.push(format!("plain {:?}: got {actual:?}", v["name"]));
            }
        }
        if got != v["output"].as_str().unwrap() {
            mismatches.push(format!("html {:?}: got {got:?}", v["name"]));
        }
    }
    for v in vectors["png"].as_array().unwrap() {
        let got = sanitize_png(&vector_png(v)).map_err(|e| e.code().to_string());
        if got != vector_expected(v) {
            mismatches.push(format!(
                "png {:?}: got {:?}",
                v["name"],
                got.map(|b| b.len())
            ));
        }
    }
    mismatches
}

fn vectors() -> Json {
    serde_json::from_str(VECTORS).unwrap()
}

#[test]
fn rust_sanitizers_answer_every_shared_vector() {
    let vectors = vectors();
    assert!(vectors["html"].as_array().unwrap().len() >= 30);
    assert!(vectors["png"].as_array().unwrap().len() >= 13);
    let mismatches = vector_mismatches(&vectors);
    assert!(mismatches.is_empty(), "{mismatches:#?}");
}

/// The comparison must catch raw HTML, a reading pasted as text and extra PNG chunks.
#[test]
fn seeded_wrong_vector_expectations_are_refused() {
    let mut vectors = vectors();
    let html = vectors["html"].as_array_mut().unwrap();
    html[1]["output"] = html[1]["input"].clone();
    let ruby = html.iter_mut().find(|v| v["plain"] == "日本語").unwrap();
    ruby["plain"] = "日本にほん語".into();
    let png = &mut vectors["png"][0];
    png["kept"] = serde_json::json!([0, 1, 2, 3, 4, 5, 6, 7]);
    let mismatches = vector_mismatches(&vectors);
    assert_eq!(mismatches.len(), 3, "{mismatches:#?}");
    assert!(mismatches[0].contains("single-quoted javascript href"));
    assert!(mismatches[1].contains("ruby"));
    assert!(mismatches[2].contains("keeps image and APNG chunks"));
}

/// An instrument simpler than the sanitizer: every `<` opens an allowed tag, the only
/// attribute is an `href` with an allowed scheme, and no executable scheme survives.
fn unsafe_markup(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    for bad in ["javascript:", "vbscript:", "data:"] {
        if lower.contains(bad) {
            return Some(bad.into());
        }
    }
    for tag in lower.split('<').skip(1) {
        let body = &tag[..tag.find('>')?];
        let body = body.strip_prefix('/').unwrap_or(body);
        let (name, attrs) = body.split_once(' ').unwrap_or((body, ""));
        if !ALLOWED_TAGS.contains(&name) {
            return Some(format!("tag <{name}>"));
        }
        let safe_href = ["href=\"http://", "href=\"https://", "href=\"mailto:"];
        if !attrs.is_empty() && (name != "a" || !safe_href.iter().any(|h| attrs.starts_with(h))) {
            return Some(format!("attributes {attrs:?} on <{name}>"));
        }
    }
    None
}

#[test]
fn every_sanitized_vector_passes_the_independent_markup_check() {
    for v in vectors()["html"].as_array().unwrap() {
        let out = sanitize_html(v["input"].as_str().unwrap()).unwrap();
        assert_eq!(unsafe_markup(&out), None, "{:?} -> {out:?}", v["name"]);
    }
}

/// Seed: the markup check refuses what a filtering sanitizer used to let through.
#[test]
fn seeded_unsafe_markup_is_refused_by_the_markup_check() {
    for leaked in [
        "<a href='javascript:alert(1)'>x</a>",
        "<img src=x onerror=alert(1)>",
        "<p onclick=\"x()\">p</p>",
        "<a href=\"java&#x73;cript:x\">x</a>",
    ] {
        assert!(unsafe_markup(leaked).is_some(), "{leaked}");
    }
}

#[test]
fn html_sanitizer_refuses_input_over_the_cap() {
    let big = "a".repeat(MAX_CLIPBOARD_BYTES + 1);
    assert_eq!(
        sanitize_html(&big),
        Err(SanitizeError::PayloadTooLarge {
            bytes: MAX_CLIPBOARD_BYTES + 1,
            max: MAX_CLIPBOARD_BYTES
        })
    );
}

#[test]
fn deep_nesting_is_capped_and_closed() {
    let deep = "<b>".repeat(MAX_DEPTH + 10) + "x";
    let out = sanitize_html(&deep).unwrap();
    assert_eq!(out.matches("<b>").count(), MAX_DEPTH);
    assert_eq!(out.matches("</b>").count(), MAX_DEPTH);
}

#[test]
fn seeded_temp_file_tracker_removes_files_on_ttl_and_destroy() {
    let f1 = std::env::temp_dir().join(format!("exact-clip-ttl-1-{}", std::process::id()));
    let f2 = std::env::temp_dir().join(format!("exact-clip-ttl-2-{}", std::process::id()));
    std::fs::write(&f1, b"a").unwrap();
    std::fs::write(&f2, b"b").unwrap();

    let mut tracker = ClipboardTempTracker::default();
    tracker.track(f1.clone(), 100);
    tracker.track(f2.clone(), 500);
    assert_eq!(tracker.sweep_expired(200), 1);
    assert!(!f1.exists());
    assert!(f2.exists());
    assert_eq!(tracker.destroy(), 1);
    assert!(!f2.exists());
}

#[allow(unsafe_code)]
fn call_ffi(
    f: unsafe extern "C" fn(*const u8, usize, *mut ExactClipboardBuffer) -> i32,
    input: &[u8],
) -> (i32, Vec<u8>) {
    let mut out = ExactClipboardBuffer {
        ptr: std::ptr::null_mut(),
        len: 0,
    };
    // SAFETY: `input` is a live slice and `out` a local the call writes.
    let status = unsafe { f(input.as_ptr(), input.len(), &mut out) };
    let bytes = if out.ptr.is_null() {
        Vec::new()
    } else {
        // SAFETY: a sanitize call lent `len` bytes at `ptr` until freed below.
        unsafe { std::slice::from_raw_parts(out.ptr, out.len) }.to_vec()
    };
    // SAFETY: `out` holds what the call wrote; freeing twice is allowed.
    unsafe {
        exact_clipboard_buffer_free(&mut out);
        exact_clipboard_buffer_free(&mut out);
    }
    assert!(out.ptr.is_null() && out.len == 0);
    (status, bytes)
}

#[allow(unsafe_code)]
fn status_code(status: i32) -> String {
    // SAFETY: the function returns a static NUL-terminated string.
    unsafe { std::ffi::CStr::from_ptr(exact_clipboard_status_code(status)) }
        .to_str()
        .unwrap()
        .to_string()
}

#[test]
fn c_abi_runs_the_same_sanitizer_on_every_vector() {
    for v in vectors()["html"].as_array().unwrap() {
        let input = v["input"].as_str().unwrap().as_bytes();
        let (status, out) = call_ffi(exact_clipboard_sanitize_html, input);
        assert_eq!(status, 0);
        assert_eq!(
            out,
            v["output"].as_str().unwrap().as_bytes(),
            "{:?}",
            v["name"]
        );
        if let Some(plain) = v["plain"].as_str() {
            let (status, text) = call_ffi(exact_clipboard_plain_text, &out);
            assert_eq!(status, 0);
            assert_eq!(text, plain.as_bytes(), "{:?}", v["name"]);
        }
    }
    for v in vectors()["png"].as_array().unwrap() {
        let (status, out) = call_ffi(exact_clipboard_sanitize_png, &vector_png(v));
        match vector_expected(v) {
            Ok(expected) => assert_eq!((status, out), (0, expected), "{:?}", v["name"]),
            Err(code) => {
                assert_eq!(status_code(status), code, "{:?}", v["name"]);
                assert!(out.is_empty());
            }
        }
    }
    assert_eq!(call_ffi(exact_clipboard_sanitize_html, &[0xff, 0xfe]).0, 9);
    assert_eq!(call_ffi(exact_clipboard_plain_text, &[0xff, 0xfe]).0, 9);
    assert_eq!(call_ffi(exact_clipboard_sanitize_html, b"").0, 0);
}

#[test]
#[allow(unsafe_code)]
fn c_abi_refuses_null_arguments_and_names_every_status() {
    let mut out = ExactClipboardBuffer {
        ptr: 0xdead_beefusize as *mut u8,
        len: 42,
    };
    // SAFETY: null input with non-zero len must zero `*out` before returning NullArgument.
    let status = unsafe { exact_clipboard_sanitize_png(std::ptr::null(), 4, &mut out) };
    assert_eq!(status, ExactClipboardStatus::NullArgument as i32);
    assert!(out.ptr.is_null() && out.len == 0);
    let mut out_html = ExactClipboardBuffer {
        ptr: 0xdead_beefusize as *mut u8,
        len: 7,
    };
    // SAFETY: same contract for sanitize_html.
    let status = unsafe { exact_clipboard_sanitize_html(std::ptr::null(), 4, &mut out_html) };
    assert_eq!(status, ExactClipboardStatus::NullArgument as i32);
    assert!(out_html.ptr.is_null() && out_html.len == 0);
    // 20-byte PNG with chunk length 0xFFFF_FFFF must return TruncatedChunk without overflowing.
    let mut overflow_png = PNG_SIGNATURE.to_vec();
    overflow_png.extend_from_slice(&0xFFFF_FFFFu32.to_be_bytes());
    overflow_png.extend_from_slice(b"IHDR");
    overflow_png.extend_from_slice(&[0u8; 4]);
    assert_eq!(
        sanitize_png(&overflow_png),
        Err(SanitizeError::TruncatedChunk)
    );
    let (overflow_status, overflow_bytes) = call_ffi(exact_clipboard_sanitize_png, &overflow_png);
    assert_eq!(overflow_status, ExactClipboardStatus::TruncatedChunk as i32);
    assert!(overflow_bytes.is_empty());
    // SAFETY: as above.
    let status = unsafe { exact_clipboard_sanitize_html(b"x".as_ptr(), 1, std::ptr::null_mut()) };
    assert_eq!(status, ExactClipboardStatus::NullArgument as i32);
    for status in ExactClipboardStatus::ALL {
        assert_eq!(status_code(status as i32), status.code());
    }
    assert_eq!(status_code(99), "UNKNOWN_STATUS");
    for error in [
        SanitizeError::PayloadTooLarge { bytes: 2, max: 1 },
        SanitizeError::InvalidPngSignature,
        SanitizeError::TruncatedChunk,
        SanitizeError::InvalidChunkType {
            chunk_type: *b"ID4T",
        },
        SanitizeError::BadChunkCrc {
            chunk_type: *b"IDAT",
        },
        SanitizeError::MissingIhdr,
        SanitizeError::MissingIend,
        SanitizeError::UnknownCriticalChunk {
            chunk_type: *b"PrVt",
        },
    ] {
        assert_eq!(ExactClipboardStatus::of(&error).code(), error.code());
    }
}

#[test]
fn read_text_returns_clipboard_text_record_shape() {
    let s = schema();
    s.validate().unwrap();
    let shape = s
        .shapes
        .iter()
        .find(|shape| shape.name == "ClipboardText")
        .expect("ClipboardText shape declared");
    assert_eq!(shape.fields.len(), 1);
    assert_eq!(shape.fields[0].name, "text");
    assert!(!shape.fields[0].optional);
    assert_eq!(
        shape.fields[0].ty,
        TypeRef::Option {
            inner: Box::new(TypeRef::String { max_bytes: None }),
        }
    );
    let read = s
        .operations
        .iter()
        .find(|op| op.name == "readText")
        .expect("readText operation declared");
    assert_eq!(
        read.result,
        TypeRef::Named {
            name: "ClipboardText".into(),
        }
    );

    let dts = exact_module_schema::codegen::generate_typescript_dts(&s);
    assert!(
        dts.content
            .contains("export interface ClipboardText {\n    text: string | null;\n  }"),
        "{}",
        dts.content
    );
    assert!(
        dts.content
            .contains("export function readText(): Promise<ClipboardText>;"),
        "{}",
        dts.content
    );
    let swift = exact_module_schema::codegen::generate_swift6(&s, "core", "ExactModules").unwrap();
    assert!(
        swift.content.contains("public struct ClipboardText:")
            && swift.content.contains("public let text: String?")
            && swift.content.contains("async throws -> ClipboardText"),
        "{}",
        swift.content
    );
    let kotlin = exact_module_schema::codegen::generate_kotlin(&s, "core").unwrap();
    assert!(
        kotlin.content.contains("data class ClipboardText(")
            && kotlin.content.contains("val text: String?")
            && kotlin.content.contains(": ClipboardText"),
        "{}",
        kotlin.content
    );
    let rust = exact_module_schema::codegen::generate_rust(&s, "core").unwrap();
    assert!(
        rust.content.contains("pub struct ClipboardText {")
            && rust.content.contains("pub text: Option<String>,")
            && rust.content.contains("-> Result<ClipboardText, String>;"),
        "{}",
        rust.content
    );
}

#[test]
fn reducer_reads_only_the_current_clipboard_item() {
    let reducer = ClipboardReducer;
    let env = StepEnv {
        now_ms: 0,
        target: Target::Ios,
        provider: "default".into(),
        grants: ["clipboard.read".into(), "clipboard.write".into()].into(),
        binding: exact_module_door::Binding::Double,
    };
    let mut state = reducer.initial_state();
    let mut id = 0;
    let mut call = |op: &str, args: BTreeMap<String, Json>| {
        id += 1;
        let (next, effects) = reducer.step(
            &state,
            &ReducerInput::Call {
                request_id: id,
                operation: op.into(),
                args,
            },
            &env,
        );
        state = next;
        let [ReducerEffect::Reply { request_id, result }] = effects.as_slice() else {
            panic!("{op} returned {effects:?}")
        };
        assert_eq!(*request_id, id);
        result.clone()
    };
    let arg = |name: &str, value| BTreeMap::from([(name.to_owned(), value)]);
    assert_eq!(call("readText", BTreeMap::new()), Ok(json!({"text": null})));
    assert_eq!(
        call("writeText", arg("text", json!("first"))),
        Ok(Json::Null)
    );
    assert_eq!(
        call("readText", BTreeMap::new()),
        Ok(json!({"text": "first"}))
    );
    let html = json!("<b>Fish &amp; chips</b>");
    assert_eq!(call("writeHtml", arg("html", html.clone())), Ok(html));
    assert_eq!(
        call("readText", BTreeMap::new()),
        Ok(json!({"text": "Fish & chips"}))
    );
    let oversized = Json::String("a".repeat(MAX_CLIPBOARD_BYTES + 1));
    assert_eq!(
        call("writeText", arg("text", oversized)),
        Err("PAYLOAD_TOO_LARGE".into())
    );
    assert_eq!(
        call("writePng", arg("png", json!([0]))),
        Err("INVALID_PNG".into())
    );
    assert_eq!(
        call("readText", BTreeMap::new()),
        Ok(json!({"text": "Fish & chips"}))
    );
    assert_eq!(
        call(
            "writePng",
            arg("png", json!(vector_png(&vectors()["png"][0])))
        ),
        Ok(Json::Null)
    );
    assert_eq!(call("readText", BTreeMap::new()), Ok(json!({"text": null})));
    assert_eq!(state.session, json!({"text": null, "html": null}));
}

#[test]
fn seeded_bare_option_read_text_is_detected() {
    fn spelling(ty: &TypeRef) -> String {
        match ty {
            TypeRef::Named { name } => name.clone(),
            TypeRef::Option { inner } => format!("option<{}>", spelling(inner)),
            TypeRef::String { .. } => "string".into(),
            other => panic!("unexpected clipboard text type: {other:?}"),
        }
    }

    let check = |s: &ModuleSchema| {
        let read = s
            .operations
            .iter()
            .find(|op| op.name == "readText")
            .expect("readText operation");
        let mut source = String::new();
        if let TypeRef::Named { name } = &read.result {
            use std::fmt::Write as _;
            let shape = s.shapes.iter().find(|sh| &sh.name == name).unwrap();
            writeln!(source, "type {name} = {{").unwrap();
            for field in &shape.fields {
                writeln!(source, "  {}: {},", field.name, spelling(&field.ty)).unwrap();
            }
            writeln!(source, "}}").unwrap();
        }
        let result = spelling(&read.result);
        let operation = &read.name;
        source.push_str(&format!(
            r#"component App:
  state notice = ""
  mutation pasted as shape {result} then applyPasted
  action paste:
    send pasted = {operation}()
  action applyPasted:
    match pasted:
      some(value):
        match value.text:
          some(t):
            notice = t
          none:
            notice = "empty"
      none:
        notice = "empty"
  view:
    text notice
"#
        ));
        let file = contract_syntax::parse(&source).unwrap();
        contract_types::check(&file, |_| false).map(|_| ())
    };
    let mut s = schema();
    check(&s).unwrap();
    let read = s
        .operations
        .iter_mut()
        .find(|op| op.name == "readText")
        .unwrap();
    read.result = TypeRef::Option {
        inner: Box::new(TypeRef::String { max_bytes: None }),
    };
    assert_eq!(check(&s).unwrap_err().id, "type-option-option");
}
