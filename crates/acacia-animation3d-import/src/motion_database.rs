//! Motion databases, baked from the clips, retarget maps and skeletons they
//! name through the runtime's own database builder.

use std::sync::Arc;

use acacia_animation3d::{
    LoadedClipSource, clip::AnimationClip3DLoader, motion_matching::builder::build_database,
    motion_matching::source::MotionDatabaseSource, retarget::RetargetMapLoader, skeleton::Skeleton3DLoader,
};
use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult};
use acacia_core::AssetId;
use acacia_loader::{AssetLoader, LoadContext};

use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed::write_single_output;
use acacia_import_core::typed_data::FieldReference;
use acacia_import_core::typed_data::TypedDataImporter;

const MOTION_DATABASE_TYPE_NAME: &str = "acacia.animation3d.motiondatabase";
const MOTION_DATABASE_ACTION: &str = "sampled-clip-features";

pub(crate) fn motion_database() -> Arc<dyn TypedDataImporter> {
    Arc::new(MotionDatabaseImporter)
}

struct MotionDatabaseImporter;

impl TypedDataImporter for MotionDatabaseImporter {
    fn type_name(&self) -> &'static str {
        MOTION_DATABASE_TYPE_NAME
    }

    /// The builder's version is part of the action, so a builder change
    /// bakes the database again.
    fn action(&self) -> String {
        format!(
            "type:{MOTION_DATABASE_TYPE_NAME}:{MOTION_DATABASE_ACTION}:{}",
            acacia_animation3d::motion_matching::builder::BUILDER_VERSION
        )
    }

    /// Every asset the bake reads, by the field that first names it.
    fn references(&self, source: AcaciaDataSource<'_>) -> Result<Vec<FieldReference>, AssetRegistryError> {
        let source = read_source(source)?;
        let mut named = vec![("skeleton".to_string(), source.skeleton)];
        for (index, clip) in source.clips.iter().enumerate() {
            named.push((format!("clips[{index}].clip_id"), clip.clip_id));
            if let Some(retarget) = clip.retarget {
                named.push((format!("clips[{index}].retarget.map"), retarget.map));
                named.push((
                    format!("clips[{index}].retarget.source_skeleton"),
                    retarget.source_skeleton,
                ));
            }
        }
        let mut seen = std::collections::HashSet::new();
        Ok(named
            .into_iter()
            .filter(|(_, asset)| seen.insert(*asset))
            .map(|(field, asset)| FieldReference::new(field, asset.to_string()))
            .collect())
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        let path = ctx.source_path();
        let fail = |error: String| AssetRegistryError::Import(format!("{path}: {error}"));
        let source = read_source(source)?;
        let skeleton = load(ctx, &Skeleton3DLoader, source.skeleton, "skeleton")?;
        let mut clips = Vec::with_capacity(source.clips.len());
        for entry in &source.clips {
            let clip = load(ctx, &AnimationClip3DLoader, entry.clip_id, "clip")?;
            // Segment ids are content hashes inside the clip object, so
            // analysis cannot declare them before the clip is read.
            if acacia_animation3d::engine::clip_tracks(&clip).resident().is_err() {
                return Err(fail(format!(
                    "clip {} streams its curves in segments; disable streaming on clips baked into a motion database",
                    entry.clip_id
                )));
            }
            let retarget = match entry.retarget {
                Some(retarget) => {
                    let map = load(ctx, &RetargetMapLoader, retarget.map, "retarget map")?;
                    if acacia_animation3d::engine::retarget_map_source_skeleton(&map) != retarget.source_skeleton {
                        return Err(fail(format!(
                            "retarget map {} converts from skeleton {}, not the authored source skeleton {}",
                            retarget.map,
                            acacia_animation3d::engine::retarget_map_source_skeleton(&map),
                            retarget.source_skeleton
                        )));
                    }
                    let from = load(ctx, &Skeleton3DLoader, retarget.source_skeleton, "skeleton")?;
                    Some((Arc::new(map), Arc::new(from)))
                }
                None => None,
            };
            let loaded = LoadedClipSource::from_assets(Arc::new(clip), source.skeleton, retarget)
                .map_err(|error| fail(format!("clip {}: {error}", entry.clip_id)))?;
            clips.push((entry.clip_source(), loaded));
        }
        let database = build_database(source.skeleton, &skeleton, &clips, &source.config)
            .map_err(|error| fail(error.to_string()))?;
        let bytes = acacia_animation3d::asset_codec::encode(&database)
            .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
        let dependencies = ctx
            .asset_dependencies()
            .iter()
            .map(acacia_asset::ImportAssetDependency::asset_id)
            .collect();
        write_single_output(ctx, MOTION_DATABASE_TYPE_NAME, &bytes, dependencies)
    }
}

fn read_source(source: AcaciaDataSource<'_>) -> Result<MotionDatabaseSource, AssetRegistryError> {
    let path = source.path();
    let source: MotionDatabaseSource = source.deserialize()?;
    source
        .validate_header()
        .map_err(|error| AssetRegistryError::Import(format!("{path}: {error}")))?;
    Ok(source)
}

/// Read a declared dependency and decode it with its runtime loader.
fn load<L: AssetLoader>(
    ctx: &ImportExecuteRequest,
    loader: &L,
    asset: AssetId,
    what: &str,
) -> Result<L::Asset, AssetRegistryError> {
    let bytes = ctx.read_asset_dependency(asset)?;
    loader
        .load(&bytes, &mut LoadContext::new(asset))
        .map_err(|error| AssetRegistryError::Import(format!("{} {what} {asset}: {error}", ctx.source_path())))
}

#[cfg(test)]
#[path = "tests/motion_database/mod.rs"]
mod tests;
