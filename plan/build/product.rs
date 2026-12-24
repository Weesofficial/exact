//! The wire reader and admission catalog must agree about which tables exist.
#[path = "../src/code_links.rs"]
#[allow(dead_code)] // The engine reads the rest.
mod code_links;

/// Whether code is flat, then whether the product links the Ibex URL binding, the Ibex
/// digests, the page source, the field defaults and the shared functions.
pub fn selected(plan: &str) -> (bool, bool, bool, bool, bool, bool) {
    let selection = readers(plan);
    println!("cargo:rustc-check-cfg=cfg(exact_field_defaults)");
    if selection.4 {
        println!("cargo:rustc-cfg=exact_field_defaults");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_functions)");
    if selection.5 {
        println!("cargo:rustc-cfg=exact_functions");
    }
    selection
}

fn readers(plan: &str) -> (bool, bool, bool, bool, bool, bool) {
    println!("cargo:rerun-if-env-changed=EXACT_ORIGIN_CODE");
    println!("cargo:rerun-if-env-changed=EXACT_CORE_LINKS");
    println!("cargo:rerun-if-changed={plan}/src/code_links.rs");
    println!("cargo:rerun-if-changed={plan}/build/product.rs");
    if let Ok(storage) = std::env::var("EXACT_ORIGIN_CODE") {
        let base = storage.strip_suffix(code_links::FUNCTION_SUFFIX);
        for paged in [false, true] {
            for defaults in [false, true] {
                if base.unwrap_or(&storage) == code_links::archive(paged, defaults) {
                    return (!paged, true, true, true, defaults, base.is_some());
                }
            }
        }
        panic!("regenerate the archive with flat or paged code");
    }
    let Some(path) = std::env::var_os("EXACT_CORE_LINKS") else {
        // Hello emits its links in the final crate, after its plan dependencies build.
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
            println!("cargo:rerun-if-env-changed=EXACT_ANDROID_PLAN");
            if std::env::var_os("EXACT_ANDROID_PLAN").is_some() {
                return (false, true, true, true, false, false);
            }
        }
        let defaults = std::env::var_os("CARGO_CFG_EXACT_NO_FIELD_DEFAULTS").is_none();
        let functions = std::env::var_os("CARGO_CFG_EXACT_NO_FUNCTIONS").is_none();
        return (false, true, true, true, defaults, functions);
    };
    let path = std::path::Path::new(&path);
    println!("cargo:rerun-if-changed={}", path.display());
    let links = std::fs::read_to_string(path).expect("read the generated core links");
    (
        links.starts_with(code_links::header(false)),
        !links.contains(code_links::NO_URL),
        !links.contains(code_links::NO_DIGEST),
        links.contains(".with_page()"),
        links.contains(code_links::FIELD_DEFAULTS),
        links.contains(code_links::FUNCTIONS),
    )
}
