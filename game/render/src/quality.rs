//! The quality ladder (LLP 1139.003 D3): the rung a world's renderer is made
//! at, from the game's `Game::quality` and the device's GPU tier, and what
//! each rung clamps of what the game left unsaid. Presentation only: nothing
//! here reaches the world, its saves or its hash.

use crate::WaterEffects;
use exact_game::{Quality, SceneSamples, AUTO_RENDER_SCALE};
use exact_gpu::GpuTier;

/// A resolved rung of the ladder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rung {
    /// What the game asked for.
    pub asked: Quality,
    /// The device's tier when the renderer was made.
    pub tier: GpuTier,
    /// The rung itself: `Auto` resolved by the tier.
    pub level: GpuTier,
}

impl Rung {
    /// `asked` under `tier`: `Auto` takes the tier's rung.
    pub fn resolve(asked: Quality, tier: GpuTier) -> Self {
        let level = match asked {
            Quality::Auto => tier,
            Quality::Low => GpuTier::Low,
            Quality::Mid => GpuTier::Mid,
            Quality::High => GpuTier::High,
        };
        Self { asked, tier, level }
    }

    /// Scene samples: one under `Low`; the game's own as the ceiling.
    pub fn samples(self, game: SceneSamples) -> SceneSamples {
        if self.level == GpuTier::Low {
            SceneSamples::One
        } else {
            game
        }
    }

    /// The world raster's scale: the rung's when `render_scale` keeps its
    /// default, [`AUTO_RENDER_SCALE`]; any other value the game returns,
    /// unchanged.
    pub fn scale(self, game: f32) -> f32 {
        if game != AUTO_RENDER_SCALE {
            return game;
        }
        match self.level {
            GpuTier::Low => 0.5,
            GpuTier::Mid => 0.75,
            GpuTier::High => 1.0,
        }
    }

    /// Clamp one frame's input. `authored_shadows`: the game inserted a
    /// `Shadows` resource, which is its own and stands.
    pub fn clamp(self, input: &mut crate::FrameInput<'_>, authored_shadows: bool) {
        if self.level == GpuTier::High {
            return;
        }
        if !authored_shadows {
            if let Some(sun) = &mut input.sun {
                match self.level {
                    GpuTier::Low => sun.shadows = None,
                    _ => {
                        if let Some(shadows) = &mut sun.shadows {
                            shadows.cascades = shadows.cascades.min(1);
                        }
                    }
                }
            }
        }
        // Local layers are memory a game's `Shadows` cannot know the device
        // has: Low keeps today's 1024² (4 MiB a layer), Mid at most 2048².
        let cap = if self.level == GpuTier::Low {
            1024
        } else {
            2048
        };
        let local = &mut input.local_shadows.resolution;
        *local = (*local).min(cap);
        // An inserted `AmbientOcclusion` is the game's, quality and all.
    }

    /// Which of a `Water` resource's effects the renderer draws: none under
    /// `Low`, both elsewhere. A present-time choice (`Renderer::set_water_effects`):
    /// the saved resource keeps the game's caustics and shafts.
    pub fn water_effects(self) -> WaterEffects {
        let on = self.level != GpuTier::Low;
        WaterEffects {
            caustics: on,
            shafts: on,
        }
    }

    fn json(self, samples: SceneSamples, scale: f32) -> String {
        let asked = match self.asked {
            Quality::Auto => "auto",
            Quality::Low => "low",
            Quality::Mid => "mid",
            Quality::High => "high",
        };
        format!(
            r#"{{"asked":"{asked}","tier":"{}","rung":"{}","samples":{},"scale":{scale}}}"#,
            self.tier.keyword(),
            self.level.keyword(),
            samples.count()
        )
    }
}

/// The raster's scale before a binding resolved a rung: the game's, full
/// size by default.
fn unresolved_scale(game: f32) -> f32 {
    if game == AUTO_RENDER_SCALE {
        1.0
    } else {
        game
    }
}

/// Valid presented raster scale: finite in `(0, 1]`.
fn valid_scale(scale: f32) -> Option<f32> {
    (scale.is_finite() && scale > 0.0 && scale <= 1.0).then_some(scale)
}

/// The resolved raster scale: the hook's override when finite in `(0, 1]`,
/// else the rung's (or unresolved game's) scale, defaulting to `1.0` if out of range.
pub(crate) fn effective_scale(rung: Option<Rung>, game: f32, hook: Option<f32>) -> f32 {
    if let Some(scale) = hook.and_then(valid_scale) {
        return scale;
    }
    let base = rung.map_or(unresolved_scale(game), |rung| rung.scale(game));
    valid_scale(base).unwrap_or(1.0)
}

/// A renderer's scene samples: the rung's, under the game's; the game's
/// before a binding resolved the rung.
pub(crate) fn samples(rung: Option<Rung>, game: SceneSamples) -> SceneSamples {
    rung.map_or(game, |rung| rung.samples(game))
}

/// The world state's `quality` row, once a binding resolved the rung.
pub(crate) fn row(
    rung: Option<Rung>,
    game: SceneSamples,
    game_scale: f32,
    hook_scale: Option<f32>,
    reply: &mut String,
) {
    if let Some(rung) = rung {
        reply.push_str(",\"quality\":");
        let scale = effective_scale(Some(rung), game_scale, hook_scale);
        reply.push_str(&rung.json(rung.samples(game), scale));
    }
}

#[cfg(test)]
mod tests {
    use super::Rung;
    use exact_game::{Quality, SceneSamples, AUTO_RENDER_SCALE};
    use exact_gpu::GpuTier;

    #[test]
    fn auto_follows_the_tier_and_a_named_rung_overrides_it() {
        assert_eq!(
            Rung::resolve(Quality::Auto, GpuTier::Low).level,
            GpuTier::Low
        );
        assert_eq!(
            Rung::resolve(Quality::Auto, GpuTier::High).level,
            GpuTier::High
        );
        assert_eq!(
            Rung::resolve(Quality::High, GpuTier::Low).level,
            GpuTier::High
        );
        assert_eq!(
            Rung::resolve(Quality::Low, GpuTier::High).level,
            GpuTier::Low
        );
    }

    #[test]
    fn a_rung_clamps_only_what_the_game_left_unsaid() {
        let low = Rung::resolve(Quality::Low, GpuTier::High);
        let mid = Rung::resolve(Quality::Mid, GpuTier::High);
        let high = Rung::resolve(Quality::High, GpuTier::Low);
        assert_eq!(low.samples(SceneSamples::Four), SceneSamples::One);
        assert_eq!(mid.samples(SceneSamples::Four), SceneSamples::Four);
        assert_eq!(
            mid.samples(SceneSamples::One),
            SceneSamples::One,
            "the game's samples are the ceiling"
        );
        assert_eq!(low.scale(AUTO_RENDER_SCALE), 0.5);
        assert_eq!(mid.scale(AUTO_RENDER_SCALE), 0.75);
        assert_eq!(high.scale(AUTO_RENDER_SCALE), 1.0);
        assert_eq!(low.scale(0.8), 0.8, "a game's own render_scale stands");
        assert_eq!(low.scale(1.0), 1.0, "an explicit full size stands too");
    }

    #[test]
    fn a_clamp_leaves_the_games_own_ambient_occlusion_and_shadows() {
        use exact_game::{AmbientOcclusion, AoQuality, Shadows};
        let sun = || crate::Sun {
            shadows: Some(Shadows::default()),
            ..Default::default()
        };
        let low = Rung::resolve(Quality::Low, GpuTier::High);
        let mut input = crate::FrameInput {
            sun: Some(sun()),
            ambient_occlusion: Some(AmbientOcclusion {
                quality: AoQuality::High,
                ..Default::default()
            }),
            ..Default::default()
        };
        low.clamp(&mut input, false);
        assert!(
            input.sun.unwrap().shadows.is_none(),
            "an unsaid sun shadow goes"
        );
        assert_eq!(input.ambient_occlusion.unwrap().quality, AoQuality::High);
        let mut kept = crate::FrameInput {
            sun: Some(sun()),
            ..Default::default()
        };
        low.clamp(&mut kept, true);
        assert!(
            kept.sun.unwrap().shadows.is_some(),
            "an inserted Shadows stands"
        );
        let mut mid = crate::FrameInput {
            sun: Some(sun()),
            ..Default::default()
        };
        Rung::resolve(Quality::Mid, GpuTier::High).clamp(&mut mid, false);
        assert_eq!(mid.sun.unwrap().shadows.unwrap().cascades, 1);
    }

    #[test]
    fn a_rung_caps_local_shadow_layers_even_when_the_game_asked() {
        let local = |level, resolution| {
            let mut input = crate::FrameInput {
                local_shadows: crate::LocalShadows {
                    resolution,
                    ..Default::default()
                },
                ..Default::default()
            };
            Rung::resolve(level, GpuTier::High).clamp(&mut input, true);
            input.local_shadows.resolution
        };
        assert_eq!(local(Quality::Low, 4096), 1024);
        assert_eq!(local(Quality::Low, 512), 512);
        assert_eq!(local(Quality::Mid, 4096), 2048);
        assert_eq!(local(Quality::High, 4096), 4096);
    }

    #[test]
    fn effective_scale_validates_hook_overrides_and_falls_back_cleanly() {
        use super::{effective_scale, row};
        let low = Some(Rung::resolve(Quality::Low, GpuTier::High));
        let mid = Some(Rung::resolve(Quality::Mid, GpuTier::High));
        let high = Some(Rung::resolve(Quality::High, GpuTier::Low));

        // None preserves existing rung / game / unresolved behavior.
        assert_eq!(effective_scale(None, AUTO_RENDER_SCALE, None), 1.0);
        assert_eq!(effective_scale(None, 0.6, None), 0.6);
        assert_eq!(effective_scale(low, AUTO_RENDER_SCALE, None), 0.5);
        assert_eq!(effective_scale(mid, AUTO_RENDER_SCALE, None), 0.75);
        assert_eq!(effective_scale(high, AUTO_RENDER_SCALE, None), 1.0);
        assert_eq!(effective_scale(low, 0.8, None), 0.8);

        // Valid hook scales in (0, 1] override both rung and game scales.
        assert_eq!(effective_scale(None, AUTO_RENDER_SCALE, Some(0.5)), 0.5);
        assert_eq!(effective_scale(low, AUTO_RENDER_SCALE, Some(0.9)), 0.9);
        assert_eq!(effective_scale(low, 1.0, Some(0.6)), 0.6);
        assert_eq!(effective_scale(high, 0.8, Some(1.0)), 1.0);
        assert_eq!(
            effective_scale(high, AUTO_RENDER_SCALE, Some(f32::MIN_POSITIVE)),
            f32::MIN_POSITIVE
        );

        // Non-finite or out-of-range hook scales are ignored and fall back.
        for bad in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            0.0,
            -0.0,
            -0.5,
            1.0001,
            2.0,
        ] {
            assert_eq!(
                effective_scale(low, AUTO_RENDER_SCALE, Some(bad)),
                0.5,
                "bad hook scale {bad:?} must fall back to Low rung"
            );
            assert_eq!(
                effective_scale(low, 0.8, Some(bad)),
                0.8,
                "bad hook scale {bad:?} must fall back to Game::render_scale"
            );
        }

        // Invalid Game::render_scale falls back to 1.0 (matching Module::render_scale).
        for bad in [f32::NAN, f32::INFINITY, 0.0, -0.25, 1.5] {
            assert_eq!(effective_scale(low, bad, None), 1.0);
            assert_eq!(effective_scale(None, bad, None), 1.0);
        }

        // Quality JSON row reports the effective hook scale and ignores invalid hook values.
        let mut reply = String::from("{");
        row(
            low,
            SceneSamples::Four,
            AUTO_RENDER_SCALE,
            Some(0.625),
            &mut reply,
        );
        assert!(reply.contains(r#""scale":0.625}"#), "{reply}");

        let mut reply = String::from("{");
        row(
            low,
            SceneSamples::Four,
            AUTO_RENDER_SCALE,
            Some(f32::NAN),
            &mut reply,
        );
        assert!(reply.contains(r#""scale":0.5}"#), "{reply}");
    }
}
