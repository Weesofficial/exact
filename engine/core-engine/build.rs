use std::{env, fs, path::PathBuf};

#[path = "../../plan/build/product.rs"]
mod product;

/// Without a product's links the engine accepts every plan.
fn family_headings() -> bool {
    println!("cargo:rerun-if-env-changed=EXACT_CORE_LINKS");
    let Some(path) = env::var_os("EXACT_CORE_LINKS").map(PathBuf::from) else {
        return true;
    };
    println!("cargo:rerun-if-changed={}", path.display());
    fs::read_to_string(path)
        .expect("read the generated core links")
        .contains(product::code_links::FAMILY_HEADINGS)
}

fn enabled(name: &str) -> bool {
    env::var_os(format!("CARGO_CFG_EXACT_{}", name.to_ascii_uppercase())).is_some()
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(exact_modal_blur)");
    println!("cargo:rustc-check-cfg=cfg(exact_field_decorations)");
    println!("cargo:rustc-check-cfg=cfg(exact_positions)");
    println!("cargo:rustc-check-cfg=cfg(exact_invokers)");
    println!("cargo:rustc-check-cfg=cfg(exact_interest)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_canvas)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_open_url)");
    println!("cargo:rustc-check-cfg=cfg(exact_popovers)");
    println!("cargo:rustc-check-cfg=cfg(exact_selection_events)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_paste)");
    println!("cargo:rustc-check-cfg=cfg(exact_composition)");
    println!("cargo:rustc-check-cfg=cfg(exact_slider_text)");
    println!("cargo:rustc-check-cfg=cfg(exact_dynamic_slider_text)");
    println!("cargo:rustc-check-cfg=cfg(exact_geometry_observers)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_type_select)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_text_export)");
    println!("cargo:rustc-check-cfg=cfg(exact_mac_focus)");
    println!("cargo:rustc-check-cfg=cfg(exact_reader_links)");
    println!("cargo:rustc-check-cfg=cfg(exact_literal_timers)");
    println!("cargo:rustc-check-cfg=cfg(exact_markdown_labels)");
    println!("cargo:rustc-check-cfg=cfg(exact_sdui)");
    println!("cargo:rustc-check-cfg=cfg(exact_back_fence_active)");
    println!("cargo:rustc-check-cfg=cfg(exact_text_root)");
    println!("cargo:rustc-check-cfg=cfg(exact_dynamic_host)");
    println!("cargo:rustc-check-cfg=cfg(exact_engine_development)");
    product::selected("../../plan");
    println!("cargo:rustc-check-cfg=cfg(exact_family_headings)");
    if family_headings() {
        println!("cargo:rustc-cfg=exact_family_headings");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_dialogs)");
    println!("cargo:rustc-check-cfg=cfg(exact_canvas_pans)");
    println!("cargo:rustc-check-cfg=cfg(exact_android_image_events)");
    println!("cargo:rustc-check-cfg=cfg(exact_dispatch_receipt)");
    let no_std = enabled("CORE_NO_STD");
    let product = enabled("CORE_PRODUCT");
    let development = env::var_os("CARGO_FEATURE_DEVELOPMENT").is_some();
    let general = !no_std && !product;
    println!("cargo:rustc-check-cfg=cfg(exact_markdown_runs)");
    println!("cargo:rustc-check-cfg=cfg(exact_no_markdown)");
    if enabled("APPLE_MARKDOWN") {
        println!("cargo:rustc-cfg=exact_markdown_labels");
    }
    if enabled("APPLE_MARKDOWN") || enabled("MARKDOWN_LABELS") || (general && enabled("TIER2_TEXT"))
    {
        println!("cargo:rustc-cfg=exact_markdown_runs");
    }
    if !product || enabled("CORE_DYNAMIC") {
        println!("cargo:rustc-cfg=exact_invokers");
        if enabled("NATIVE") && !enabled("HOST_APPKIT") {
            println!("cargo:rustc-cfg=exact_dynamic_slider_text");
        }
    }
    // Origin cannot receive copies of a Mac's pasted files.
    println!("cargo:rerun-if-env-changed=EXACT_ORIGIN_CODE");
    if enabled("HOST_APPKIT")
        && (!product || enabled("CORE_DYNAMIC"))
        && env::var_os("EXACT_ORIGIN_CODE").is_none()
    {
        println!("cargo:rustc-cfg=exact_mac_paste");
    }
    if general {
        println!("cargo:rustc-cfg=exact_dynamic_host");
        if enabled("HOST_APPKIT") && enabled("NATIVE") {
            println!("cargo:rustc-cfg=exact_reader_links");
        }
        if development {
            println!("cargo:rustc-cfg=exact_engine_development");
        }
        // The general native engine accepts every plan. Release archives select their handlers.
        if enabled("NATIVE") {
            println!("cargo:rustc-cfg=exact_selection_events");
        }
    }
    let dynamic_canvas = general && enabled("ANDROID_CANVAS");
    if dynamic_canvas {
        println!("cargo:rustc-cfg=exact_canvas_pans");
    }
    if dynamic_canvas && enabled("CANVAS_IMAGES") && enabled("NATIVE") {
        println!("cargo:rustc-cfg=exact_android_image_events");
    }
    let back = enabled("BACK_FENCE") || enabled("DIALOGS");
    if !no_std && back {
        println!("cargo:rustc-cfg=exact_back_fence_active");
    }
    if !no_std
        && (back || dynamic_canvas || enabled("CANVAS_PANS") || enabled("ANDROID_IMAGE_EVENTS"))
    {
        println!("cargo:rustc-cfg=exact_dispatch_receipt");
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(output.join("sides_visit.rs"), sides_visit()).unwrap();
}

fn sides_visit() -> String {
    let catalogue = "../../scene/tables/scene.json";
    println!("cargo:rerun-if-changed={catalogue}");
    let table: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(catalogue).unwrap()).unwrap();
    let (mut fields, mut visits) = (String::new(), String::new());
    for t in table["tables"].as_array().unwrap() {
        let (Some(rows), Some(name)) = (t["rows"].as_str(), t["name"].as_str()) else {
            continue;
        };
        if rows == "nodes" {
            continue;
        }
        let cfg = if t["sparse_extension"] == true {
            match t["feature"].as_str() {
                None => "#[cfg(not(any(target_os = \"ios\", exact_no_scene_colours)))] ".into(),
                Some("sdui") => {
                    "#[cfg(all(not(any(target_os = \"ios\", exact_no_scene_colours)), any(not(target_os = \"android\"), exact_sdui)))] ".into()
                }
                Some(other) => panic!("map the sparse scene feature {other} to its selection"),
            }
        } else {
            match t["feature"].as_str() {
                None => String::new(),
                Some("images") => "#[cfg(exact_canvas_images)] ".into(),
                Some("native") if t["standalone"].as_str().is_some_and(enabled) => String::new(),
                Some("native") => "#[cfg(exact_native)] ".into(),
                Some("admission") => "#[cfg(exact_scene_admission)] ".into(),
                Some("vectors") => "#[cfg(exact_vectors)] ".into(),
                Some("sdui") => "#[cfg(any(not(target_os = \"android\"), exact_sdui))] ".into(),
                Some("tier2_text") => "#[cfg(exact_tier2_text)] ".into(),
                Some("audio") => "#[cfg(exact_audio)] ".into(),
                Some("field_decorations") => "#[cfg(exact_field_decorations)] ".into(),
                Some("hatches") => "#[cfg(exact_hatches)] ".into(),
                Some(other) => panic!("map the scene feature {other} to its selection"),
            }
        };
        fields += &format!("{cfg}{rows},\n");
        visits += &format!("{cfg}add::<exact_scene::{name}>(scene, identities, {rows});\n");
    }
    let destructure = format!("let exact_scene::Sides {{\n{fields}}} = sides;\n");
    format!("{{\n{destructure}{visits}}}\n")
}
