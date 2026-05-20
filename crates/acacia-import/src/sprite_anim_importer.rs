//! `.spriteanim` importer.
//!
//! Reads a TOML descriptor that lists sprite references and per-frame
//! durations, resolves each reference to an `AssetId` via
//! [`ImportContext::resolve_asset_reference`], and emits a single
//! `StoredSpriteAnimation` cached as a `.sprite-anim` TOML file (the
//! extension the runtime [`acacia_sprite::SpriteAnimationLoader`] picks up).

use std::fs;
use std::path::Path;

use acacia_asset::{
    hash_bytes, AssetRegistryError, ImportContext, ImportOutput, ImportResult, Importer,
};
use acacia_sprite::sprite_asset::StoredSpriteAnimation;
use acacia_sprite::LoopMode;
use serde::Deserialize;

pub const SPRITE_ANIM_IMPORTER_VERSION: &str = "1";

#[derive(Debug, Deserialize)]
pub struct SpriteAnimFile {
    pub animation: AnimationSection,
}

#[derive(Debug, Deserialize)]
pub struct AnimationSection {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub fps: Option<f32>,
    #[serde(default)]
    pub frame_duration: Option<f32>,
    #[serde(default = "default_loop")]
    #[serde(rename = "loop")]
    pub loop_playback: bool,
    #[serde(default)]
    pub direction: Option<AnimDirection>,
    #[serde(default)]
    pub frames: Vec<AnimFrame>,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnimDirection {
    Forward,
    PingPong,
    Reverse,
}

#[derive(Debug, Deserialize)]
pub struct AnimFrame {
    pub sprite: String,
    #[serde(default)]
    pub duration: Option<f32>,
}

fn default_loop() -> bool {
    true
}

pub struct SpriteAnimImporter;

impl Importer for SpriteAnimImporter {
    fn extensions(&self) -> &[&str] {
        &["spriteanim"]
    }

    fn version(&self) -> &'static str {
        SPRITE_ANIM_IMPORTER_VERSION
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let text = fs::read_to_string(&ctx.source_path)?;
        let file: SpriteAnimFile = toml::from_str(&text).map_err(|err| {
            AssetRegistryError::Import(format!("failed to parse '{}': {err}", ctx.source_path))
        })?;

        if file.animation.frames.is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "{} contains no [[animation.frames]] entries",
                ctx.source_path
            )));
        }

        let mut frame_ids = Vec::with_capacity(file.animation.frames.len());
        for frame in &file.animation.frames {
            let id = ctx.resolve_asset_reference(&frame.sprite).ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "{} could not resolve frame reference '{}'",
                    ctx.source_path, frame.sprite
                ))
            })?;
            ctx.dependencies.push(id);
            frame_ids.push(id);
        }

        let frame_duration = file
            .animation
            .frame_duration
            .or_else(|| {
                file.animation
                    .fps
                    .map(|fps| if fps > 0.0 { 1.0 / fps } else { 0.0 })
            })
            .or_else(|| file.animation.frames.first().and_then(|f| f.duration))
            .unwrap_or(1.0 / 12.0);

        // The direction enum carries authoring intent. Today only `forward`
        // maps directly to a runtime loop mode; ping-pong/reverse will land
        // when the animator clip-driver consumes them. For now they degrade
        // to the configured loop/once setting.
        let _direction = file.animation.direction.unwrap_or(AnimDirection::Forward);

        let stored = StoredSpriteAnimation {
            frames: frame_ids.clone(),
            frame_duration,
            loop_mode: if file.animation.loop_playback {
                LoopMode::Loop
            } else {
                LoopMode::Once
            },
        };

        let toml_str = toml::to_string(&stored).map_err(|err| {
            AssetRegistryError::Import(format!("failed to serialize animation: {err}"))
        })?;
        let cache_bin = ctx.cache_path(ctx.asset_id);
        let cache_bin_path = Path::new(&cache_bin);
        let cache_parent = cache_bin_path.parent().ok_or_else(|| {
            AssetRegistryError::Import("anim cache path has no parent".to_string())
        })?;
        fs::create_dir_all(cache_parent)?;
        let output_path = cache_parent.join(format!("{}.sprite-anim", ctx.asset_id));
        fs::write(&output_path, toml_str.as_bytes())?;
        let output_hash = hash_bytes(toml_str.as_bytes());

        let dependencies = std::mem::take(&mut ctx.dependencies);
        Ok(ImportResult {
            output_path: output_path.to_string_lossy().to_string(),
            output_hash: output_hash.clone(),
            dependencies: dependencies.clone(),
            outputs: vec![ImportOutput {
                asset_id: ctx.asset_id,
                subasset: None,
                type_name: "SpriteAnimation".to_string(),
                output_path: output_path.to_string_lossy().to_string(),
                output_hash,
                dependencies,
            }],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    #[test]
    fn parses_minimal_animation() {
        let text = r#"
[animation]
name = "walk"
fps = 8
loop = true

[[animation.frames]]
sprite = "textures/hero.png#sprite/idle_0"
duration = 0.125

[[animation.frames]]
sprite = "textures/hero.png#sprite/idle_1"
"#;
        let parsed: SpriteAnimFile = toml::from_str(text).expect("parse");
        assert_eq!(parsed.animation.frames.len(), 2);
        assert_eq!(parsed.animation.fps, Some(8.0));
        assert!(parsed.animation.loop_playback);
    }

    #[test]
    fn fails_when_reference_does_not_resolve() {
        let dir = std::env::temp_dir().join(format!("acacia-anim-test-{}", AssetId::new()));
        std::fs::create_dir_all(&dir).expect("dir");
        let cache_dir = dir.join("cache");
        std::fs::create_dir_all(&cache_dir).expect("cache");
        let source = dir.join("walk.spriteanim");
        std::fs::write(
            &source,
            r#"
[animation]

[[animation.frames]]
sprite = "textures/nope.png"
"#,
        )
        .expect("write");
        let mut ctx = ImportContext::new(
            AssetId::new(),
            source.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
        );
        let err = match SpriteAnimImporter.import(&mut ctx) {
            Ok(_) => panic!("expected error when sprite reference does not resolve"),
            Err(e) => e,
        };
        match err {
            AssetRegistryError::Import(msg) => {
                assert!(msg.contains("could not resolve frame reference"), "{msg}");
            }
            other => panic!("unexpected error variant: {other:?}"),
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
