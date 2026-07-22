use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

mod builtins;
#[cfg(test)]
mod catalog_tests;

use acacia_asset::{ImportStage, Importer, PlatformProfile};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImporterDescriptor {
    pub id: String,
    pub algorithm_version: String,
    pub package: String,
    pub extensions: Vec<String>,
    pub stage: ImportStage,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ImporterRegistrationError {
    #[error("importer id must not be empty")]
    EmptyId,
    #[error("importer id `{id}` is malformed")]
    MalformedId { id: String },
    #[error("importer `{id}` must declare a non-empty algorithm version")]
    EmptyAlgorithmVersion { id: String },
    #[error("importer `{id}` must declare a non-empty package")]
    EmptyPackage { id: String },
    #[error("importer `{id}` declares malformed package `{package}`")]
    MalformedPackage { id: String, package: String },
    #[error("importer `{id}` must declare at least one extension")]
    EmptyExtensions { id: String },
    #[error("importer `{id}` declares malformed extension `{extension}`")]
    MalformedExtension { id: String, extension: String },
    #[error("importer `{id}` declares extension `{extension}` more than once")]
    DuplicateDeclaredExtension { id: String, extension: String },
    #[error("importer id `{id}` is already registered")]
    DuplicateImporterId { id: String },
    #[error(
        "extension `{extension}` is already owned by importer `{owner_id}` and cannot also be owned by `{contender_id}`"
    )]
    DuplicateExtensionOwner {
        extension: String,
        owner_id: String,
        contender_id: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ImporterResolutionError {
    #[error("source `{path}` has no file extension")]
    MissingExtension { path: PathBuf },
    #[error("source `{path}` has a non-UTF-8 file extension")]
    NonUtf8Extension { path: PathBuf },
    #[error("file extension `{extension}` is malformed")]
    MalformedExtension { extension: String },
    #[error("no importer owns file extension `{extension}`")]
    UnknownExtension { extension: String },
    #[error("no importer is registered with id `{id}`")]
    UnknownImporterId { id: String },
}

pub struct ImporterRegistry {
    importers: Vec<Box<dyn Importer>>,
    descriptors: Vec<ImporterDescriptor>,
    extension_map: HashMap<String, usize>,
    id_map: HashMap<String, usize>,
}

impl ImporterRegistry {
    pub fn new() -> Self {
        Self {
            importers: Vec::new(),
            descriptors: Vec::new(),
            extension_map: HashMap::new(),
            id_map: HashMap::new(),
        }
    }

    pub fn register(&mut self, importer: impl Importer) -> Result<(), ImporterRegistrationError> {
        let metadata = importer.metadata();
        let id = metadata.id.to_string();
        validate_importer_id(&id)?;
        if metadata.algorithm_version.is_empty() {
            return Err(ImporterRegistrationError::EmptyAlgorithmVersion { id });
        }
        if metadata.package.is_empty() {
            return Err(ImporterRegistrationError::EmptyPackage { id });
        }
        if !is_canonical_token(metadata.package) {
            return Err(ImporterRegistrationError::MalformedPackage {
                id,
                package: metadata.package.to_string(),
            });
        }
        if self.id_map.contains_key(&id) {
            return Err(ImporterRegistrationError::DuplicateImporterId { id });
        }

        let declared_extensions = metadata.extensions;
        if declared_extensions.is_empty() {
            return Err(ImporterRegistrationError::EmptyExtensions { id });
        }

        let mut extensions = Vec::with_capacity(declared_extensions.len());
        let mut declared = HashSet::with_capacity(declared_extensions.len());
        for extension in declared_extensions {
            let normalized = normalize_extension(extension).ok_or_else(|| {
                ImporterRegistrationError::MalformedExtension {
                    id: id.clone(),
                    extension: (*extension).to_string(),
                }
            })?;
            if !declared.insert(normalized.clone()) {
                return Err(ImporterRegistrationError::DuplicateDeclaredExtension {
                    id: id.clone(),
                    extension: normalized,
                });
            }
            if let Some(owner_idx) = self.extension_map.get(&normalized) {
                return Err(ImporterRegistrationError::DuplicateExtensionOwner {
                    extension: normalized,
                    owner_id: self.descriptors[*owner_idx].id.clone(),
                    contender_id: id.clone(),
                });
            }
            extensions.push(normalized);
        }

        let idx = self.importers.len();
        self.importers.push(Box::new(importer));
        self.descriptors.push(ImporterDescriptor {
            id: id.clone(),
            algorithm_version: metadata.algorithm_version.to_string(),
            package: metadata.package.to_string(),
            extensions: extensions.clone(),
            stage: metadata.stage,
        });
        self.id_map.insert(id, idx);
        for extension in extensions {
            self.extension_map.insert(extension, idx);
        }
        Ok(())
    }

    pub(super) fn register_builtin(&mut self, importer: impl Importer) {
        self.register(importer)
            .expect("built-in importer metadata must form a valid, collision-free catalog");
    }

    pub fn resolve(&self, path: &Path) -> Result<&dyn Importer, ImporterResolutionError> {
        let extension =
            path.extension()
                .ok_or_else(|| ImporterResolutionError::MissingExtension {
                    path: path.to_path_buf(),
                })?;
        let extension =
            extension
                .to_str()
                .ok_or_else(|| ImporterResolutionError::NonUtf8Extension {
                    path: path.to_path_buf(),
                })?;
        self.resolve_extension(extension)
    }

    pub fn resolve_extension(
        &self,
        extension: &str,
    ) -> Result<&dyn Importer, ImporterResolutionError> {
        let normalized = normalize_extension(extension).ok_or_else(|| {
            ImporterResolutionError::MalformedExtension {
                extension: extension.to_string(),
            }
        })?;
        let idx = self.extension_map.get(&normalized).ok_or_else(|| {
            ImporterResolutionError::UnknownExtension {
                extension: normalized,
            }
        })?;
        Ok(self.importers[*idx].as_ref())
    }

    pub fn resolve_by_id(&self, id: &str) -> Result<&dyn Importer, ImporterResolutionError> {
        let idx = self
            .id_map
            .get(id)
            .ok_or_else(|| ImporterResolutionError::UnknownImporterId { id: id.to_string() })?;
        Ok(self.importers[*idx].as_ref())
    }

    pub fn has_importer_for_file(&self, path: &Path) -> bool {
        self.resolve(path).is_ok()
    }

    pub fn descriptors(&self) -> Vec<ImporterDescriptor> {
        self.descriptors.clone()
    }

    /// Build an `ImportPipeline` from this registry, transferring all
    /// importers into the pipeline. Uses the default `desktop` profile.
    pub fn into_pipeline(
        self,
        asset_dir: impl Into<std::path::PathBuf>,
        cache_dir: impl Into<std::path::PathBuf>,
    ) -> crate::pipeline::ImportPipeline {
        self.into_pipeline_with_profile(asset_dir, cache_dir, PlatformProfile::default())
    }

    /// Build an `ImportPipeline` targeted at a specific platform profile.
    pub fn into_pipeline_with_profile(
        self,
        asset_dir: impl Into<std::path::PathBuf>,
        cache_dir: impl Into<std::path::PathBuf>,
        profile: PlatformProfile,
    ) -> crate::pipeline::ImportPipeline {
        crate::pipeline::ImportPipeline::with_importer_registry(asset_dir, cache_dir, profile, self)
    }
}

impl Default for ImporterRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn validate_importer_id(id: &str) -> Result<(), ImporterRegistrationError> {
    if id.is_empty() {
        return Err(ImporterRegistrationError::EmptyId);
    }
    if !is_canonical_token(id) {
        return Err(ImporterRegistrationError::MalformedId { id: id.to_string() });
    }
    Ok(())
}

fn is_canonical_token(value: &str) -> bool {
    value.is_ascii()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn normalize_extension(extension: &str) -> Option<String> {
    if extension.is_empty()
        || !extension.is_ascii()
        || !extension
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    Some(extension.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::copy_importer::CopyImporter;
    #[cfg(feature = "acacia-import-gltf")]
    use crate::gltf_importer::GltfImporter;
    #[cfg(feature = "acacia-render")]
    use crate::image_importer::ImageImporter;
    use std::path::PathBuf;

    #[test]
    fn builtins_registration_is_split_by_package_domain() {
        let builtins_src = include_str!("registry/builtins.rs");
        let packages_src = include_str!("registry/builtins/packages.rs");

        assert!(
            builtins_src.contains("packages::register_enabled_importers"),
            "built-in importer registry root must delegate package importer registration"
        );
        for token in [
            "register_render_importers",
            "register_render2d_importers",
            "register_render3d_importers",
            "register_acaciadata_importer",
            "register_gltf_importer",
            "register_fbx_importer",
            "register_obj_importer",
            "register_audio_importers",
            "register_video_importers",
            "register_terrain_importers",
            "register_ui_importers",
        ] {
            assert!(
                packages_src.contains(token),
                "package importer registry module must own `{token}`"
            );
            assert!(
                !builtins_src.contains(token),
                "built-in importer registry root must not own `{token}`"
            );
        }
    }

    #[test]
    fn unknown_extension_is_rejected() {
        let mut registry = ImporterRegistry::new();
        registry
            .register(CopyImporter)
            .expect("register copy importer");
        assert_eq!(
            registry
                .resolve(Path::new("archive.zip"))
                .err()
                .expect("zip should be unsupported"),
            ImporterResolutionError::UnknownExtension {
                extension: "zip".to_string()
            }
        );
    }

    #[cfg(feature = "acacia-import-gltf")]
    #[test]
    fn registered_importer_returned_for_known_extension() {
        let mut registry = ImporterRegistry::new();
        registry
            .register(CopyImporter)
            .expect("register copy importer");
        registry
            .register(GltfImporter::default())
            .expect("register glTF importer");
        let importer = registry.resolve(Path::new("model.glb")).unwrap();
        assert!(importer.metadata().extensions.contains(&"glb"));
        assert!(importer.metadata().extensions.contains(&"gltf"));
        assert_eq!(
            registry
                .resolve_by_id("gltf")
                .map(|importer| importer.metadata().id),
            Ok("gltf")
        );
    }

    #[cfg(feature = "acacia-render")]
    #[test]
    fn case_insensitive_extension_lookup() {
        let mut registry = ImporterRegistry::new();
        registry
            .register(CopyImporter)
            .expect("register copy importer");
        registry
            .register(ImageImporter::default())
            .expect("register image importer");
        let importer = registry.resolve(Path::new("photo.PNG")).unwrap();
        assert!(importer.metadata().extensions.contains(&"png"));
    }

    #[cfg(all(
        feature = "acacia-render",
        feature = "acacia-render2d",
        feature = "acacia-render3d",
        feature = "acacia-import-gltf",
        feature = "acacia-import-fbx",
        feature = "acacia-import-obj",
        feature = "acacia-animation",
        feature = "acacia-audio",
        feature = "acacia-terrain",
        feature = "acacia-ui"
    ))]
    #[test]
    fn with_defaults_has_all_importers() {
        let registry = ImporterRegistry::with_defaults();

        let glb = registry.resolve(Path::new("a.glb")).unwrap();
        assert!(glb.metadata().extensions.contains(&"glb"));

        let fbx = registry.resolve(Path::new("character.fbx")).unwrap();
        assert!(fbx.metadata().extensions.contains(&"fbx"));

        let obj = registry.resolve(Path::new("prop.obj")).unwrap();
        assert!(obj.metadata().extensions.contains(&"obj"));
        assert_eq!(
            registry
                .resolve_by_id("obj")
                .map(|importer| importer.metadata().id),
            Ok("obj")
        );

        let png = registry.resolve(Path::new("b.png")).unwrap();
        assert!(png.metadata().extensions.contains(&"png"));

        let hdr = registry.resolve(Path::new("sky.hdr")).unwrap();
        assert!(hdr.metadata().extensions.contains(&"hdr"));

        let txt = registry.resolve(Path::new("c.txt")).unwrap();
        assert!(txt.metadata().extensions.contains(&"txt"));

        let wgsl = registry.resolve(Path::new("d.wgsl")).unwrap();
        assert!(wgsl.metadata().extensions.contains(&"wgsl"));

        let wav = registry.resolve(Path::new("e.wav")).unwrap();
        assert!(wav.metadata().extensions.contains(&"wav"));

        let ogg = registry.resolve(Path::new("f.ogg")).unwrap();
        assert!(ogg.metadata().extensions.contains(&"ogg"));

        let tileset_import = registry
            .resolve(Path::new("terrain.tilesetimport"))
            .unwrap();
        assert!(tileset_import
            .metadata()
            .extensions
            .contains(&"tilesetimport"));

        let tmx = registry.resolve(Path::new("level.tmx")).unwrap();
        assert!(tmx.metadata().extensions.contains(&"tmx"));
        assert_eq!(
            tmx.metadata().algorithm_version,
            crate::TILED_MAP_IMPORTER_FINGERPRINT,
            "tmx should map to TiledMapImporter"
        );

        let terrain = registry.resolve(Path::new("world.terrain-tile")).unwrap();
        assert!(terrain.metadata().extensions.contains(&"terrain-tile"));
        assert_eq!(
            terrain.metadata().algorithm_version,
            crate::TERRAIN_TILE_IMPORTER_V1,
            "terrain-tile should map to TerrainTileImporter"
        );

        let tmj = registry.resolve(Path::new("level.tmj")).unwrap();
        assert!(tmj.metadata().extensions.contains(&"tmj"));
        assert_eq!(
            tmj.metadata().algorithm_version,
            crate::TILED_MAP_IMPORTER_FINGERPRINT,
            "tmj should map to TiledMapImporter"
        );

        let html = registry.resolve(Path::new("ui/hud.html")).unwrap();
        assert!(html.metadata().extensions.contains(&"html"));
        assert_eq!(
            html.metadata().algorithm_version,
            crate::UI_DOCUMENT_IMPORTER_V1,
            "html should map to UIDocumentImporter"
        );

        let ids = registry
            .descriptors()
            .into_iter()
            .map(|descriptor| descriptor.id)
            .collect::<Vec<_>>();
        assert!(ids.contains(&"copy".to_string()));
        assert!(ids.contains(&"image".to_string()));
        assert!(ids.contains(&"shader".to_string()));
    }

    #[cfg(feature = "acacia-ui")]
    #[test]
    fn registry_with_packages_only_registers_enabled_package_importers() {
        let registry = ImporterRegistry::with_profile_and_filter(PlatformProfile::default(), |p| {
            matches!(
                p,
                "acacia-core" | "acacia-input" | "acacia-render" | "acacia-ui"
            )
        });

        assert!(registry.has_importer_for_file(Path::new("ui/hud.html")));
        assert!(registry.has_importer_for_file(Path::new("copy.txt")));
        assert!(registry.has_importer_for_file(Path::new("data.acaciadata")));
        assert!(!registry.has_importer_for_file(Path::new("level.tmx")));
        assert!(!registry.has_importer_for_file(Path::new("model.fbx")));
        assert!(!registry.has_importer_for_file(Path::new("sound.wav")));
        assert!(!registry.has_importer_for_file(Path::new("world.terrain-tile")));

        let ids = registry
            .descriptors()
            .into_iter()
            .map(|descriptor| descriptor.id)
            .collect::<Vec<_>>();
        assert!(!ids.contains(&"tiled-map".to_string()));
        assert!(!ids.contains(&"fbx".to_string()));
        assert!(!ids.contains(&"audio".to_string()));
        assert!(ids.contains(&"acaciadata".to_string()));
        assert!(!ids.contains(&"terrain-tile".to_string()));
    }

    #[cfg(feature = "acacia-animation")]
    #[test]
    fn registry_with_animation_package_registers_acaciadata_importer() {
        let registry = ImporterRegistry::with_profile_and_filter(PlatformProfile::default(), |p| {
            matches!(p, "acacia-core" | "acacia-animation")
        });

        assert!(registry.has_importer_for_file(Path::new("data.acaciadata")));
        assert!(!registry.has_importer_for_file(Path::new("level.tmx")));

        let ids = registry
            .descriptors()
            .into_iter()
            .map(|descriptor| descriptor.id)
            .collect::<Vec<_>>();
        assert!(ids.contains(&"acaciadata".to_string()));
    }

    #[cfg(feature = "acacia-terrain")]
    #[test]
    fn registry_with_terrain_package_registers_terrain_importer() {
        let registry = ImporterRegistry::with_profile_and_filter(PlatformProfile::default(), |p| {
            matches!(
                p,
                "acacia-core" | "acacia-render" | "acacia-render3d" | "acacia-terrain"
            )
        });
        assert!(registry.has_importer_for_file(Path::new("world.terrain-tile")));
        assert!(!registry.has_importer_for_file(Path::new("model.fbx")));
        assert!(!registry.has_importer_for_file(Path::new("model.glb")));
        assert!(!registry.has_importer_for_file(Path::new("model.obj")));
        assert!(!registry.has_importer_for_file(Path::new("level.tmx")));
    }

    #[cfg(all(
        feature = "acacia-render3d",
        feature = "acacia-import-gltf",
        feature = "acacia-import-fbx",
        feature = "acacia-import-obj"
    ))]
    #[test]
    fn model_format_packages_register_independently() {
        let render3d =
            ImporterRegistry::with_profile_and_filter(PlatformProfile::default(), |package| {
                matches!(package, "acacia-core" | "acacia-render" | "acacia-render3d")
            });
        assert!(!render3d.has_importer_for_file(Path::new("model.gltf")));
        assert!(!render3d.has_importer_for_file(Path::new("model.fbx")));
        assert!(!render3d.has_importer_for_file(Path::new("model.obj")));

        for (package, extension) in [
            ("acacia-import-gltf", "gltf"),
            ("acacia-import-fbx", "fbx"),
            ("acacia-import-obj", "obj"),
        ] {
            let registry =
                ImporterRegistry::with_profile_and_filter(PlatformProfile::default(), |enabled| {
                    matches!(enabled, "acacia-core" | "acacia-render" | "acacia-render3d")
                        || enabled == package
                });
            assert!(registry.has_importer_for_file(Path::new(&format!("model.{extension}"))));
            for other in ["gltf", "fbx", "obj"] {
                if other != extension {
                    assert!(!registry.has_importer_for_file(Path::new(&format!("model.{other}"))));
                }
            }
        }
    }

    #[test]
    fn into_pipeline_creates_working_pipeline() {
        let id = acacia_core::AssetId::new();
        let asset_dir = std::env::temp_dir().join(format!("acacia-reg-test-a-{}", id));
        let cache_dir = std::env::temp_dir().join(format!("acacia-reg-test-c-{}", id));
        std::fs::create_dir_all(&asset_dir).expect("create asset dir");
        std::fs::create_dir_all(&cache_dir).expect("create cache dir");

        let source = asset_dir.join("data.txt");
        std::fs::write(&source, b"some text data").expect("write source");

        let registry = ImporterRegistry::with_defaults();
        let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
        let result = pipeline.import_file(&source);
        assert!(result.is_ok(), "pipeline from registry should import txt");

        std::fs::remove_dir_all(&asset_dir).ok();
        std::fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn file_with_no_extension_is_rejected() {
        let registry = ImporterRegistry::with_defaults();
        let path = PathBuf::from("Makefile");
        assert_eq!(
            registry
                .resolve(&path)
                .err()
                .expect("extensionless source should be unsupported"),
            ImporterResolutionError::MissingExtension { path }
        );
    }
}
