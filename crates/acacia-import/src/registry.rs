use std::collections::HashMap;
use std::path::Path;

use acacia_asset::Importer;

/// Registry that maps file extensions to their importer implementations.
///
/// Each extension is mapped to an index into the `importers` vec. When no
/// specific importer is registered for a given extension, the fallback
/// importer is returned.
pub struct ImporterRegistry {
    importers: Vec<Box<dyn Importer>>,
    extension_map: HashMap<String, usize>,
    fallback_idx: usize,
}

impl ImporterRegistry {
    /// Create a new registry with the given fallback importer.
    ///
    /// The fallback is used for any file extension that has no specific
    /// importer registered.
    pub fn new(fallback: impl Importer) -> Self {
        let importers = vec![Box::new(fallback) as Box<dyn Importer>];
        Self {
            importers,
            extension_map: HashMap::new(),
            fallback_idx: 0,
        }
    }

    /// Register an importer for one or more extensions.
    ///
    /// The importer is stored once and all its declared extensions are mapped
    /// to it. Extensions are stored in lowercase for case-insensitive lookup.
    pub fn register(&mut self, importer: impl Importer) {
        let idx = self.importers.len();
        let extensions: Vec<String> = importer
            .extensions()
            .iter()
            .map(|e| e.to_lowercase())
            .collect();
        self.importers.push(Box::new(importer));
        for ext in extensions {
            self.extension_map.insert(ext, idx);
        }
    }

    /// Get the importer for a file based on its extension.
    ///
    /// Falls back to the default importer if no specific one is registered.
    pub fn get_for_file(&self, path: &Path) -> &dyn Importer {
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if let Some(&idx) = self.extension_map.get(&ext.to_lowercase()) {
                return self.importers[idx].as_ref();
            }
        }
        self.importers[self.fallback_idx].as_ref()
    }

    /// Return all registered importers (including the fallback).
    pub fn all_importers(&self) -> &[Box<dyn Importer>] {
        &self.importers
    }

    /// Create a registry pre-populated with all built-in importers.
    ///
    /// The built-in set includes:
    /// - `CopyImporter` as fallback (txt, json, toml, yaml)
    /// - `GltfImporter` for gltf, glb
    /// - `FbxImporter` for fbx
    /// - `ImageImporter` for png, jpg, jpeg, tga, bmp, hdr, exr
    /// - `ShaderImporter` for wgsl
    /// - `AudioImporter` for wav, ogg
    pub fn with_defaults() -> Self {
        let mut registry = Self::new(crate::copy_importer::CopyImporter);
        registry.register(crate::gltf_importer::GltfImporter);
        registry.register(crate::fbx_importer::FbxImporter);
        registry.register(crate::image_importer::ImageImporter::default());
        registry.register(crate::shader_importer::ShaderImporter);
        registry.register(crate::audio_importer::AudioImporter);
        registry
    }

    /// Build an `ImportPipeline` from this registry, transferring all
    /// importers into the pipeline.
    pub fn into_pipeline(
        self,
        asset_dir: impl Into<std::path::PathBuf>,
        cache_dir: impl Into<std::path::PathBuf>,
    ) -> crate::pipeline::ImportPipeline {
        let mut pipeline = crate::pipeline::ImportPipeline::new(asset_dir, cache_dir);
        for importer in self.importers {
            pipeline.register_importer_boxed(importer);
        }
        pipeline
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::copy_importer::CopyImporter;
    use crate::gltf_importer::GltfImporter;
    use crate::image_importer::ImageImporter;
    use std::path::PathBuf;

    #[test]
    fn fallback_returned_for_unknown_extension() {
        let registry = ImporterRegistry::new(CopyImporter);
        let importer = registry.get_for_file(Path::new("archive.zip"));
        assert!(importer.extensions().contains(&"txt"));
    }

    #[test]
    fn registered_importer_returned_for_known_extension() {
        let mut registry = ImporterRegistry::new(CopyImporter);
        registry.register(GltfImporter);
        let importer = registry.get_for_file(Path::new("model.glb"));
        assert!(importer.extensions().contains(&"glb"));
        assert!(importer.extensions().contains(&"gltf"));
    }

    #[test]
    fn case_insensitive_extension_lookup() {
        let mut registry = ImporterRegistry::new(CopyImporter);
        registry.register(ImageImporter::default());
        let importer = registry.get_for_file(Path::new("photo.PNG"));
        assert!(importer.extensions().contains(&"png"));
    }

    #[test]
    fn with_defaults_has_all_importers() {
        let registry = ImporterRegistry::with_defaults();

        let glb = registry.get_for_file(Path::new("a.glb"));
        assert!(glb.extensions().contains(&"glb"));

        let fbx = registry.get_for_file(Path::new("character.fbx"));
        assert!(fbx.extensions().contains(&"fbx"));

        let png = registry.get_for_file(Path::new("b.png"));
        assert!(png.extensions().contains(&"png"));

        let hdr = registry.get_for_file(Path::new("sky.hdr"));
        assert!(hdr.extensions().contains(&"hdr"));

        let txt = registry.get_for_file(Path::new("c.txt"));
        assert!(txt.extensions().contains(&"txt"));

        let wgsl = registry.get_for_file(Path::new("d.wgsl"));
        assert!(wgsl.extensions().contains(&"wgsl"));

        let wav = registry.get_for_file(Path::new("e.wav"));
        assert!(wav.extensions().contains(&"wav"));

        let ogg = registry.get_for_file(Path::new("f.ogg"));
        assert!(ogg.extensions().contains(&"ogg"));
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
    fn file_with_no_extension_uses_fallback() {
        let registry = ImporterRegistry::with_defaults();
        let importer = registry.get_for_file(&PathBuf::from("Makefile"));
        assert!(importer.extensions().contains(&"txt"));
    }
}
