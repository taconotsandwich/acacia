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
//! The effect has three kinds of asset dependency, all registered here so the
//! asset system drives them to `Loaded` alongside the effect:
//!
//! - the optional `texture`, stored as a bare [`AssetId`] (the concrete
//!   `Texture` lives in `acacia-gpu`, which this crate deliberately does not
//!   depend on);
//! - the optional `mesh` instanced by `RenderMode::Mesh`, stored as a typed
//!   [`AssetRef<Mesh>`](acacia_core::AssetRef);
//! - each `sub_emitters` child effect, stored as a typed
//!   [`AssetRef<ParticleEffect>`](acacia_core::AssetRef) — a `ParticleEffect`
//!   depending on other `ParticleEffect`s.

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

        // Register every referenced asset so the system resolves them alongside
        // the effect.
        if let Some(texture) = effect.texture {
            ctx.add_dependency(texture);
        }
        // A nil mesh reference is an authoring hole, not a dependency; the
        // render side warns once and keeps the emitter visible.
        #[cfg(feature = "particles3d")]
        if !effect.mesh.is_nil() {
            ctx.add_dependency(effect.mesh.id());
        }
        for sub in &effect.sub_emitters {
            // A nil child reference is an authoring hole, not a dependency.
            if !sub.effect.is_nil() {
                ctx.add_dependency(sub.effect.id());
            }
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

    use crate::effect::{
        EmitterShapeDesc, ModifierDesc, RenderMode, SortMode, SubEmitterEventDesc,
    };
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

    #[cfg(feature = "particles3d")]
    #[test]
    fn registers_mesh_as_dependency() {
        let mesh_id = AssetId::new();
        let toml = format!(
            r#"
type = "acacia.particles.ParticleEffect"
spawn_rate = 10.0
speed_range = [1.0, 1.0]
lifetime_range = [1.0, 1.0]
max_particles = 32
render_mode = "Mesh"
mesh = "{mesh_id}"
"#,
        );

        let mut ctx = LoadContext::new(AssetId::new());
        let effect = ParticleEffectLoader
            .load(&bake(toml.as_bytes()), &mut ctx)
            .expect("effect with mesh should load");

        assert_eq!(effect.render_mode, RenderMode::Mesh);
        assert_eq!(effect.mesh.id(), mesh_id);
        assert_eq!(ctx.dependencies, vec![mesh_id]);
    }

    #[cfg(feature = "particles3d")]
    #[test]
    fn omitted_mesh_is_not_a_dependency() {
        let toml = r#"
type = "acacia.particles.ParticleEffect"
spawn_rate = 10.0
speed_range = [1.0, 1.0]
lifetime_range = [1.0, 1.0]
max_particles = 32
render_mode = "Mesh"
"#;

        let mut ctx = LoadContext::new(AssetId::new());
        let effect = ParticleEffectLoader
            .load(&bake(toml.as_bytes()), &mut ctx)
            .expect("effect without mesh should load");

        assert!(effect.mesh.is_nil());
        assert!(ctx.dependencies.is_empty());
    }

    #[test]
    fn registers_sub_emitter_children_as_dependencies() {
        let texture_id = AssetId::new();
        let spark_id = AssetId::new();
        let smoke_id = AssetId::new();
        let toml = format!(
            r#"
type = "acacia.particles.ParticleEffect"
spawn_rate = 10.0
speed_range = [1.0, 1.0]
lifetime_range = [1.0, 1.0]
max_particles = 32
texture = "{texture_id}"

[[sub_emitters]]
event = "Collision"
effect = "{spark_id}"
count = 4

[[sub_emitters]]
event = "Death"
effect = "{smoke_id}"

[[sub_emitters]]
event = "Birth"
effect = "00000000-0000-0000-0000-000000000000"
"#,
        );

        let mut ctx = LoadContext::new(AssetId::new());
        let effect = ParticleEffectLoader
            .load(&bake(toml.as_bytes()), &mut ctx)
            .expect("effect with sub-emitters should load");

        assert_eq!(effect.sub_emitters.len(), 3);
        assert_eq!(effect.sub_emitters[0].event, SubEmitterEventDesc::Collision);
        assert_eq!(effect.sub_emitters[0].effect.id(), spark_id);
        assert_eq!(effect.sub_emitters[0].count, 4);
        // An omitted count releases one particle per firing.
        assert_eq!(effect.sub_emitters[1].count, 1);
        // Texture and every non-nil child are dependencies; the nil child is an
        // authoring hole, not something to chase through the asset server.
        assert_eq!(ctx.dependencies, vec![texture_id, spark_id, smoke_id]);
    }

    #[test]
    fn invalid_binary_yields_deserialize_error() {
        let mut ctx = LoadContext::new(AssetId::new());
        let result = ParticleEffectLoader.load(b"not an acacia binary value", &mut ctx);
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
