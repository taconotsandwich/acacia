use crate::platform::PlatformError;

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error(transparent)]
    Platform(#[from] PlatformError),

    #[error(transparent)]
    Node(#[from] acacia_node::NodeError),

    #[error(transparent)]
    Import(#[from] acacia_import::ImportFailure),

    #[error(transparent)]
    AssetRegistry(#[from] acacia_asset::AssetRegistryError),

    #[error(transparent)]
    Asset(#[from] acacia_loader::AssetError),

    #[error(transparent)]
    NativeAot(#[from] acacia_scripting_build::NativeAotError),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_import::{
        ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase,
    };

    #[test]
    fn conversion_preserves_the_structured_import_failure() {
        let failure = ImportFailure::new(
            ImportFailurePhase::Publication,
            ImportFailureKind::StoreRejected,
            acacia_asset::ImportTarget::default(),
            ImportFailureContext::Project {
                project_root: "/project".to_string(),
            },
            "publication rejected",
        )
        .unwrap();

        let BuildError::Import(converted) = BuildError::from(failure.clone()) else {
            panic!("import failure converted through the wrong build error variant");
        };
        assert_eq!(converted, failure);
    }
}
