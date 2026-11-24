//! Which model format a source is, and the local files its parser finds
//! beside it.

use std::path::{Path, PathBuf};

use super::{
    ModelDependency, StagedDependencyKind, source_relative_path, validate_model_reference,
};
use crate::error::ImportCliError as CliError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModelFormat {
    Fbx,
    Gltf,
    Glb,
    Obj,
}

impl ModelFormat {
    pub(super) fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension().and_then(|ext| ext.to_str())?;
        match ext.to_ascii_lowercase().as_str() {
            "fbx" => Some(Self::Fbx),
            "gltf" => Some(Self::Gltf),
            "glb" => Some(Self::Glb),
            "obj" => Some(Self::Obj),
            _ => None,
        }
    }

    pub(super) fn dependencies(self, source: &Path) -> Result<Vec<ModelDependency>, CliError> {
        let source_dir = source.parent().ok_or_else(|| {
            CliError::Other(format!(
                "model source has no parent directory: {}",
                source.display()
            ))
        })?;
        let discovered: Vec<(String, PathBuf, bool)> = match self {
            #[cfg(feature = "acacia-import-fbx")]
            Self::Fbx => discovered(acacia_fbx::fbx_model_dependencies(source, source_dir)),
            #[cfg(feature = "acacia-import-obj")]
            Self::Obj => discovered(acacia_obj::obj_model_dependencies(source, source_dir)),
            #[cfg(feature = "acacia-import-gltf")]
            Self::Gltf | Self::Glb => {
                discovered(acacia_gltf::gltf_model_dependencies(source, source_dir))
            }
            #[cfg(not(feature = "acacia-import-fbx"))]
            Self::Fbx => Err(uncompiled_format(source, "acacia-import-fbx")),
            #[cfg(not(feature = "acacia-import-obj"))]
            Self::Obj => Err(uncompiled_format(source, "acacia-import-obj")),
            #[cfg(not(feature = "acacia-import-gltf"))]
            Self::Gltf | Self::Glb => Err(uncompiled_format(source, "acacia-import-gltf")),
        }?;
        let mut dependencies = Vec::with_capacity(discovered.len());
        for (reference, source_path, texture) in discovered {
            validate_model_reference(&reference)?;
            dependencies.push(ModelDependency {
                reference,
                source_relative_path: source_relative_path(source_dir, &source_path)?,
                source_path,
                kind: if texture {
                    StagedDependencyKind::Texture
                } else {
                    StagedDependencyKind::Auxiliary
                },
            });
        }
        Ok(dependencies)
    }
}

/// The reference, source path and texture flag of every local file a model
/// format's parser found beside the source.
#[cfg(any(
    feature = "acacia-import-fbx",
    feature = "acacia-import-gltf",
    feature = "acacia-import-obj"
))]
fn discovered(
    found: Result<
        Vec<acacia_model_import::ModelSourceDependency>,
        acacia_asset::AssetRegistryError,
    >,
) -> Result<Vec<(String, PathBuf, bool)>, CliError> {
    Ok(found?
        .into_iter()
        .map(|dependency| {
            (
                dependency.reference().to_owned(),
                dependency.source_path().to_owned(),
                dependency.is_texture(),
            )
        })
        .collect())
}

/// Each model format's parser comes with its import package; a CLI built
/// without that package cannot stage the format.
#[cfg(not(all(
    feature = "acacia-import-fbx",
    feature = "acacia-import-gltf",
    feature = "acacia-import-obj"
)))]
fn uncompiled_format(source: &Path, package: &str) -> CliError {
    CliError::Other(format!(
        "{} needs the {package} engine package, which this build does not compile",
        source.display()
    ))
}
