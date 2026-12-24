//! The product link header is also the plan crate's build input. It selects
//! the representation before the registry that includes the links compiles.

/// Start a generated registry with its owned bytecode policy.
pub const fn header(paged: bool) -> &'static str {
    if paged {
        "{\n    const PAGED_CODE: bool = true;\n"
    } else {
        "{\n    const PAGED_CODE: bool = false;\n"
    }
}

/// This decoder selection also links the optional table into the product's plan type.
pub const FIELD_DEFAULTS: &str = ".with_field_defaults()";

/// Shared arithmetic in a generated registry or an archive built before its registry.
pub const FUNCTIONS: &str = ".with_functions()";
/// Archive marker for the arithmetic table and opcode.
pub const FUNCTION_SUFFIX: &str = "+functions";

/// The engine's build input for a plan with a `live` source. Without it a product holds
/// none of the code that asks again.
pub const LIVE_READS: &str = ".with_live_reads()";
/// Archive marker for `live` sources, after the marker for functions.
pub const LIVE_SUFFIX: &str = "+live";

/// Archives select their reader before the product links are available.
pub const fn archive(paged: bool, defaults: bool) -> &'static str {
    match (paged, defaults) {
        (false, false) => "flat",
        (false, true) => "flat+defaults",
        (true, false) => "paged",
        (true, true) => "paged+defaults",
    }
}

/// A fixed program can omit the URL binding. A replaceable program keeps it.
pub const NO_URL: &str = "\n// Ibex prelude without URL\n";

/// A fixed program without a granted digest call can omit the SHA implementations.
pub const NO_DIGEST: &str = "\n// Ibex prelude without digest\n";

/// The engine's build input for a plan with a heading in a family other than the system's:
/// it publishes the weight in the text style row. A replaceable program keeps it.
pub const FAMILY_HEADINGS: &str = "// family headings\n";
