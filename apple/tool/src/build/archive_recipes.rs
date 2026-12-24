// Both flavors use Cargo's release profile. Only development hosts select this fact.
const IOS_DEVELOPMENT: &str = "exact_ios_development";

fn rust_archive_in(target: &str, directory: &str, package: &str) -> Vec<String> {
    let mut args = strings(&["rustc", "--locked"]);
    args.extend(staticlib_args(target, directory, package));
    args
}

fn staticlib_args(target: &str, directory: &str, package: &str) -> Vec<String> {
    strings(&[
        "-p",
        package,
        "--release",
        "--lib",
        "--target",
        target,
        "--crate-type",
        "staticlib",
        "--target-dir",
        directory,
        "--config",
        catalogue::RELEASE_CONFIG,
    ])
}

fn cfgs<const N: usize>(flags: [(bool, &str); N]) -> impl Iterator<Item = &str> {
    selected(flags).flat_map(|flag| ["--cfg", flag])
}

fn catalogue_flags(flags: &mut Vec<&str>, catalogue: &str, images: bool) {
    let base = catalogue.strip_suffix("-images").unwrap_or(catalogue);
    let vectors = base.starts_with("rust-vectors");
    let admission = matches!(base, "rust-admission" | "rust-vectors-admission");
    let native = admission || matches!(base, "rust-native" | "rust-vectors-native");
    let typography =
        native || images || matches!(base, "rust-typography" | "rust-vectors-typography");
    flags.extend(cfgs([
        (vectors, "exact_vectors"),
        (typography, "exact_typography"),
        (native, "exact_native"),
        (admission, "exact_scene_admission"),
        (images, "exact_canvas_images"),
        (images && vectors, "exact_vector_images"),
    ]));
}

// Both flavors use Cargo's release profile. Only shipping archives trade
// extra code generation time for a smaller executable (LLP 1258.002 D3).
fn release_size_flags(target: &str, development: bool) -> &'static [&'static str] {
    const FLAGS: &[&str] = &["-Cpasses=mergefunc", "-Cllvm-args=-mergefunc-use-aliases"];
    if !development && (target == "aarch64-apple-ios" || target.ends_with("-apple-darwin")) {
        FLAGS
    } else {
        &[]
    }
}

fn push_rustflags(args: &mut Vec<String>, flags: &[&str]) {
    if !flags.is_empty() {
        args.extend([
            "--config".into(),
            format!("build.rustflags=['{}']", flags.join("','")),
        ]);
    }
}

fn session_readers(field_defaults: bool, functions: bool, live_reads: bool) -> Vec<&'static str> {
    cfgs([
        (true, "exact_literal_timers"),
        (!field_defaults, "exact_no_field_defaults"),
        (!functions, "exact_no_functions"),
        (!live_reads, "exact_no_live_reads"),
    ])
    .collect()
}

#[cfg(any(unix, test))]
fn archive_recipes(simulator: bool) -> Vec<Vec<String>> {
    let mut recipes = Vec::new();
    let target = catalogue::target(simulator);
    let mut add = |catalogue: &str, packages: &[&str]| {
        let mut flags = Vec::new();
        catalogue_flags(&mut flags, catalogue, false);
        if catalogue.ends_with("-images") {
            flags.extend(["--cfg", "exact_vector_images"]);
        }
        let directory = format!("target/skelios/{catalogue}");
        for &package in packages {
            let mut args = rust_archive_in(target, &directory, &format!("exact-apple-{package}"));
            if catalogue == "rust" && package == "session" {
                let fixed: Vec<_> = cfgs([
                    (true, "exact_core_product"),
                    (true, "exact_core_no_std"),
                    (true, "exact_text_root"),
                ])
                .collect();
                push_rustflags(&mut args, &fixed);
            } else {
                push_rustflags(&mut args, &flags);
            }
            push_rustflags(&mut args, &session_readers(false, false, false));
            push_rustflags(&mut args, release_size_flags(target, false));
            recipes.push(args);
        }
    };
    let vectors = ["vectors", "image-reports", "images-shown"];
    for suffix in ["", "-typography", "-native", "-admission"] {
        let catalogue = format!("rust-vectors{suffix}");
        add(&catalogue, &vectors);
        add(&format!("{catalogue}-images"), &vectors);
    }
    let native = [
        "transport",
        "inputs",
        "session",
        "images",
        "image-reports",
        "shown",
        "images-shown",
    ];
    add("rust-native", &native);
    add("rust-admission", &native);
    add("rust-typography", &native[2..]);
    add("rust", &native);
    recipes
}
