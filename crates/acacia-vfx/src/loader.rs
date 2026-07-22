//! Loader that bridges the importer-emitted particle-effect cache and the
//! runtime [`ParticleEffect`] asset.
//!
//! The pattern mirrors `acacia-material`: deserialize the stored binary form and
//! resolve every referenced [`AssetId`] through
//! [`LoadContext::add_dependency`]. A particle effect is authored as a
//! `.acaciadata` document whose catalog `type_name` is
//! `"acacia.particles.ParticleEffect"`; the document carries a top-level
//! `type = "acacia.particles.ParticleEffect"` envelope field that serde ignores
//! ([`ParticleEffect`] has no `deny_unknown_fields`).
//!
//! The effect's optional `texture` is the one asset dependency: it is stored as
//! a bare [`AssetId`] (the concrete `Texture` lives in `acacia-gpu`, which this
//! crate deliberately does not depend on) and registered here so the asset
//! system drives the texture to `Loaded` alongside the effect.

use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

use crate::effect::ParticleEffect;

/// Loads `.acaciadata` files with header `type = "acacia.particles.ParticleEffect"`
/// into [`ParticleEffect`].
pub struct ParticleEffectLoader;

impl AssetLoader for ParticleEffectLoader {
    type Asset = ParticleEffect;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<ParticleEffect, AssetError> {
        let value = acacia_binary::binary_value::decode(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        // The `type = "..."` envelope key is ignored via serde's
        // implicit-ignore behavior (`ParticleEffect` has no
        // `deny_unknown_fields`), exactly like the material loaders.
        let effect: ParticleEffect = acacia_binary::from_value(value)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;

        // The optional particle texture is the sole asset dependency; register
        // it so the asset system resolves it alongside the effect.
        if let Some(texture) = effect.texture {
            ctx.add_dependency(texture);
        }

        Ok(effect)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    use crate::effect::{EmitterShapeDesc, ModifierDesc, RenderMode, SortMode};
    use crate::modifier::Modifier;
    use glam::{Vec2, Vec3};

    fn bake(source: &[u8]) -> Vec<u8> {
        let text = std::str::from_utf8(source).expect("particle fixture is UTF-8");
        let value = toml::from_str::<acacia_binary::Value>(text).expect("particle fixture parses");
        acacia_binary::binary_value::encode(&value)
    }

    #[test]
    fn loads_authored_dust_effect_with_envelope_header() {
        // A realistic authored dust effect, including the `type = "..."`
        // envelope line that serde must ignore.
        let toml = r#"
type = "acacia.particles.ParticleEffect"
spawn_rate = 0.0
speed_range = [1.2, 3.0]
lifetime_range = [0.55, 0.95]
max_particles = 64

[shape]
type = "Hemisphere"
radius = 0.35

[[bursts]]
time = 0.0
count = 24
cycles = 0
interval = 0.0

[[modifiers]]
type = "Gravity"
acceleration = [0.0, -9.81, 0.0]

[[modifiers]]
type = "SizeOverLifetime"
curve.keys = [
    { t = 0.0, value = 0.2 },
    { t = 1.0, value = 0.8 },
]

[[modifiers]]
type = "ColorOverLifetime"
gradient.keys = [
    { t = 0.0, value = [1.0, 1.0, 1.0, 1.0] },
    { t = 1.0, value = [1.0, 1.0, 1.0, 0.0] },
]
"#;

        let mut ctx = LoadContext::new(AssetId::new());
        let effect = ParticleEffectLoader
            .load(&bake(toml.as_bytes()), &mut ctx)
            .expect("authored dust effect should load");

        assert_eq!(effect.spawn_rate, 0.0);
        assert_eq!(effect.speed_range, (1.2, 3.0));
        assert_eq!(effect.lifetime_range, (0.55, 0.95));
        assert_eq!(effect.max_particles, 64);
        assert_eq!(effect.shape, EmitterShapeDesc::Hemisphere { radius: 0.35 });
        assert_eq!(effect.render_mode, RenderMode::Billboard);
        assert_eq!(effect.sorting, SortMode::None);

        assert_eq!(effect.bursts.len(), 1);
        let burst = effect.bursts[0];
        assert_eq!(burst.time, 0.0);
        assert_eq!(burst.count, 24);
        assert_eq!(burst.cycles, 0);
        assert_eq!(burst.interval, 0.0);

        assert_eq!(effect.modifiers.len(), 3);
        assert_eq!(
            effect.modifiers[0],
            ModifierDesc::Gravity {
                acceleration: Vec3::new(0.0, -9.81, 0.0),
            }
        );
        // The descriptors project onto the runtime modifier lists for both
        // dimensions (gravity drops its z component in 2D).
        let m3 = effect.modifiers_3d();
        let m2 = effect.modifiers_2d();
        assert_eq!(
            m3[0],
            Modifier::Gravity {
                acceleration: Vec3::new(0.0, -9.81, 0.0),
            }
        );
        assert_eq!(
            m2[0],
            Modifier::Gravity {
                acceleration: Vec2::new(0.0, -9.81),
            }
        );

        // No texture referenced -> no dependencies recorded.
        assert!(ctx.dependencies.is_empty());
        assert!(effect.texture.is_none());
    }

    #[test]
    fn registers_texture_as_dependency() {
        let texture_id = AssetId::new();
        let toml = format!(
            r#"
type = "acacia.particles.ParticleEffect"
spawn_rate = 10.0
speed_range = [1.0, 1.0]
lifetime_range = [1.0, 1.0]
max_particles = 32
texture = "{texture_id}"
"#,
        );

        let mut ctx = LoadContext::new(AssetId::new());
        let effect = ParticleEffectLoader
            .load(&bake(toml.as_bytes()), &mut ctx)
            .expect("effect with texture should load");

        assert_eq!(effect.texture, Some(texture_id));
        assert_eq!(ctx.dependencies, vec![texture_id]);
    }

    #[test]
    fn invalid_toml_yields_deserialize_error() {
        let toml = b"this is not valid toml {{{{";
        let mut ctx = LoadContext::new(AssetId::new());
        let result = ParticleEffectLoader.load(&bake(toml), &mut ctx);
        match result {
            Err(AssetError::Deserialize(_)) => {}
            other => panic!("expected Deserialize error, got: {other:?}"),
        }
    }

    #[test]
    fn extensions_are_acaciadata() {
        assert_eq!(ParticleEffectLoader.extensions(), &["acaciadata"]);
    }
}
