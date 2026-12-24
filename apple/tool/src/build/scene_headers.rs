//! Exhaustive selection of generated `Scene.h` / `Scene.swift` header pairs across
//! feature catalogues (`LLP 1236.000` D3).

impl super::core_product::Selected {
    pub(super) fn scene_headers(
        &self,
        admission: bool,
        vectors: bool,
        native: bool,
        typography: bool,
        images: bool,
    ) -> (&'static str, &'static str) {
        use exact_scene::OptionalHeaders::{Native, Standalone};
        let tier2 = self.is_tier2();
        let hatches = self.config.hatches;
        let audio = self.config.playback.audio;
        let keys = self.config.shortcut_rows;
        let hints = self.config.button_hints;
        if !native && !admission && (keys || hints) {
            Standalone(keys, hints, typography, vectors, images, tier2).headers()
        } else if audio || hatches {
            Native(audio, hatches, admission, vectors, images, tier2).headers()
        } else {
            scene_headers(admission, vectors, native, typography, images, tier2)
        }
    }
}

/// Select the generated C and Swift scene header pair for the build's active catalogue.
pub fn scene_headers(
    admission: bool,
    vectors: bool,
    native: bool,
    typography: bool,
    images: bool,
    tier2: bool,
) -> (&'static str, &'static str) {
    let select = if images {
        exact_scene_images::scene_headers
    } else {
        exact_scene::scene_headers
    };
    select(admission, vectors, native, typography, tier2)
}

#[cfg(test)]
#[path = "scene_headers_tests.rs"]
mod tests;
