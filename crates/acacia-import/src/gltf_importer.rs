use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, ImportValidateSettingsRequest, Importer, ImporterMetadata,
};

/// Importer for glTF and GLB files.
///
/// Delegates to [`acacia_gltf::GltfImporter`], injecting an
/// [`AtexTextureEncoder`](crate::atex_texture_encoder::AtexTextureEncoder) so
/// embedded textures are compressed through the same ATEX pipeline standalone
/// image files get, keyed to the exact import target.
#[derive(Debug, Clone, Copy)]
pub struct GltfImporter {
    animation_enabled: bool,
}

impl GltfImporter {
    pub const fn new(animation_enabled: bool) -> Self {
        Self { animation_enabled }
    }

    const fn capabilities(&self) -> acacia_model_import::ModelImportCapabilities {
        acacia_gltf::model_import_capabilities(
            self.animation_enabled && cfg!(feature = "acacia-animation3d"),
        )
    }
}

impl Default for GltfImporter {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Importer for GltfImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "gltf",
            if self.animation_enabled && cfg!(feature = "acacia-animation3d") {
                acacia_gltf::GLTF_IMPORTER_ANIMATED_ALGORITHM
            } else {
                acacia_gltf::GLTF_IMPORTER_STATIC_ALGORITHM
            },
            "acacia-import-gltf",
            ["gltf", "glb"],
            ImportStage::Aggregate,
        )
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let encoder = crate::atex_texture_encoder::AtexTextureEncoder::from_target(ctx.target());
        acacia_gltf::GltfImporter.import_with_encoder_and_animation(
            ctx,
            &encoder,
            self.animation_enabled,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_model_import::model_import_settings_schema(self.capabilities())
    }

    fn validate_settings(
        &self,
        request: &ImportValidateSettingsRequest,
    ) -> Result<(), AssetRegistryError> {
        acacia_model_import::decode_model_import_settings(&request.settings, self.capabilities())?;
        Ok(())
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(acacia_gltf::GltfImporter
            .analyze_with_animation(
                request,
                self.animation_enabled && cfg!(feature = "acacia-animation3d"),
            )?
            .with_action_variant(self.metadata().algorithm_version)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn make_temp_dir() -> PathBuf {
        let id = AssetId::new();
        let dir = std::env::temp_dir().join(format!("acacia-gltf-test-{}", id));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    /// Build a minimal valid GLB containing a single triangle.
    fn build_triangle_glb() -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        for idx in [0u16, 1, 2] {
            bin.extend_from_slice(&idx.to_le_bytes());
        }
        bin.extend_from_slice(&[0u8, 0]);

        let positions: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        for p in &positions {
            for f in p {
                bin.extend_from_slice(&f.to_le_bytes());
            }
        }

        let bin_len = bin.len() as u32;

        let json_str = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":1}},"indices":0}}]}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":6}},{{"buffer":0,"byteOffset":8,"byteLength":36}}],"accessors":[{{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},{{"bufferView":1,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}}],"buffers":[{{"byteLength":{bin_len}}}]}}"#
        );

        let json_bytes = json_str.as_bytes();
        let json_padded_len = (json_bytes.len() + 3) & !3;
        let mut json_chunk: Vec<u8> = json_bytes.to_vec();
        while json_chunk.len() < json_padded_len {
            json_chunk.push(0x20);
        }

        let bin_padded_len = (bin.len() + 3) & !3;
        let mut bin_chunk = bin.clone();
        while bin_chunk.len() < bin_padded_len {
            bin_chunk.push(0x00);
        }

        let total_len = 12 + 8 + json_padded_len + 8 + bin_padded_len;

        let mut glb: Vec<u8> = Vec::with_capacity(total_len);
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total_len as u32).to_le_bytes());

        glb.extend_from_slice(&(json_padded_len as u32).to_le_bytes());
        glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
        glb.extend_from_slice(&json_chunk);

        glb.extend_from_slice(&(bin_padded_len as u32).to_le_bytes());
        glb.extend_from_slice(&0x004E4942u32.to_le_bytes());
        glb.extend_from_slice(&bin_chunk);

        glb
    }

    #[test]
    fn extensions_include_gltf_and_glb() {
        let importer = GltfImporter::default();
        let exts = importer.metadata().extensions;
        assert!(exts.iter().any(|extension| extension == "gltf"));
        assert!(exts.iter().any(|extension| extension == "glb"));
    }

    #[test]
    fn import_extracts_mesh_from_glb() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("model.glb");
        fs::write(&source_file, build_triangle_glb()).expect("write source");

        let asset_id = AssetId::new();
        let ctx = crate::test_support::execute_request(
            asset_id,
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            GltfImporter::default().settings_schema().defaults(),
        );

        let result = GltfImporter::default()
            .execute(&ctx)
            .expect("import should succeed");

        assert!(
            result.outputs[0].output_path.ends_with(".acaciadata"),
            "output should be the canonical cache file, got: {}",
            result.outputs[0].output_path,
        );
        assert!(Path::new(&result.outputs[0].output_path).is_file());

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_rejects_invalid_glb() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("bad.glb");
        fs::write(&source_file, b"not valid glb data").expect("write source");

        let asset_id = AssetId::new();
        let ctx = crate::test_support::execute_request(
            asset_id,
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            GltfImporter::default().settings_schema().defaults(),
        );

        let result = GltfImporter::default().execute(&ctx);
        assert!(result.is_err(), "invalid GLB should produce an error");

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn disabled_animation_package_suppresses_animation_outputs() {
        let cache_dir = make_temp_dir();
        let source_file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../acacia-gltf/tests/fixtures/SimpleSkinEmbedded.gltf");
        let ctx = crate::test_support::execute_request(
            AssetId::new(),
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            GltfImporter::new(false).settings_schema().defaults(),
        );
        let result = GltfImporter::new(false)
            .execute(&ctx)
            .expect("import static glTF through animation-capable binary");

        assert_eq!(
            GltfImporter::new(false).metadata().algorithm_version,
            acacia_gltf::GLTF_IMPORTER_STATIC_ALGORITHM
        );
        #[cfg(feature = "acacia-animation3d")]
        assert_eq!(
            GltfImporter::new(true).metadata().algorithm_version,
            acacia_gltf::GLTF_IMPORTER_ANIMATED_ALGORITHM
        );

        assert!(result.outputs.iter().all(|output| !matches!(
            output.type_name.as_str(),
            "acacia.animation3d.skeleton"
                | "acacia.animation3d.skin"
                | "acacia.animation3d.animationclip3d"
                | "acacia.animation3d.animationgraph"
                | "acacia.animation3d.morphtargetdata"
        )));

        fs::remove_dir_all(&cache_dir).ok();
    }

    /// A tiny 4x4 RGBA PNG for embedding as a glTF texture.
    fn tiny_png() -> Vec<u8> {
        use image::{ExtendedColorType, ImageEncoder};
        let mut pixels = Vec::with_capacity(4 * 4 * 4);
        for y in 0u32..4 {
            for x in 0u32..4 {
                pixels.extend_from_slice(&[(x * 60) as u8, (y * 60) as u8, 40, 255]);
            }
        }
        let mut buf = Vec::new();
        image::codecs::png::PngEncoder::new(&mut buf)
            .write_image(&pixels, 4, 4, ExtendedColorType::Rgba8)
            .expect("encode png");
        buf
    }

    /// Build a GLB: one textured triangle whose base-color slot references an
    /// embedded PNG stored in a buffer view.
    fn build_textured_glb(png: &[u8]) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        for idx in [0u16, 1, 2] {
            bin.extend_from_slice(&idx.to_le_bytes());
        }
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let pos_off = bin.len();
        for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for f in p {
                bin.extend_from_slice(&f.to_le_bytes());
            }
        }
        let uv_off = bin.len();
        for uv in [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]] {
            for f in uv {
                bin.extend_from_slice(&f.to_le_bytes());
            }
        }
        let img_off = bin.len();
        let img_len = png.len();
        bin.extend_from_slice(png);
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }

        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"mesh":0}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":1,"TEXCOORD_0":2}},"indices":0,"material":0}}]}}],
"materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}}],
"textures":[{{"source":0}}],
"images":[{{"bufferView":3,"mimeType":"image/png"}}],
"accessors":[
 {{"bufferView":0,"componentType":5123,"type":"SCALAR","count":3}},
 {{"bufferView":1,"componentType":5126,"type":"VEC3","count":3,"min":[0.0,0.0,0.0],"max":[1.0,1.0,0.0]}},
 {{"bufferView":2,"componentType":5126,"type":"VEC2","count":3}}],
"bufferViews":[
 {{"buffer":0,"byteOffset":0,"byteLength":6}},
 {{"buffer":0,"byteOffset":{pos_off},"byteLength":36}},
 {{"buffer":0,"byteOffset":{uv_off},"byteLength":24}},
 {{"buffer":0,"byteOffset":{img_off},"byteLength":{img_len}}}],
"buffers":[{{"byteLength":{}}}]}}"#,
            bin.len()
        );

        let json_bytes = json.as_bytes();
        let json_pad = (json_bytes.len() + 3) & !3;
        let mut json_chunk = json_bytes.to_vec();
        json_chunk.resize(json_pad, 0x20);
        let bin_pad = (bin.len() + 3) & !3;
        let mut bin_chunk = bin.clone();
        bin_chunk.resize(bin_pad, 0x00);

        let total = 12 + 8 + json_pad + 8 + bin_pad;
        let mut glb = Vec::with_capacity(total);
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total as u32).to_le_bytes());
        glb.extend_from_slice(&(json_pad as u32).to_le_bytes());
        glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
        glb.extend_from_slice(&json_chunk);
        glb.extend_from_slice(&(bin_pad as u32).to_le_bytes());
        glb.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        glb.extend_from_slice(&bin_chunk);
        glb
    }

    #[test]
    fn embedded_texture_is_compressed_to_atex_through_wrapper() {
        use acacia_loader::{AssetLoader, LoadContext};

        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();
        let source_file = source_dir.join("textured.glb");
        fs::write(&source_file, build_textured_glb(&tiny_png())).expect("write source");

        let ctx = crate::test_support::execute_request_for(
            AssetId::new(),
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            source_dir.to_string_lossy().to_string(),
            GltfImporter::default().settings_schema().defaults(),
            acacia_asset::ImportTarget::standard("macos", acacia_asset::ImportRole::Client)
                .unwrap(),
        );
        let result = GltfImporter::default()
            .execute(&ctx)
            .expect("textured glTF import");

        // The embedded texture is emitted as an ATEX subasset whose fragment
        // selects the baked-data loader rather than retaining the source PNG.
        let texture = result
            .outputs
            .iter()
            .find(|output| output.subasset.as_deref() == Some("texture/0.acaciadata"))
            .expect("embedded texture emitted at texture/0.acaciadata");
        assert_eq!(texture.type_name, "acacia.image.texture");

        let bytes = fs::read(&texture.output_path).expect("read texture sub-asset");
        assert_eq!(
            &bytes[..4],
            b"ATEX",
            "embedded texture must be an ATEX container, not raw PNG"
        );

        // It loads through the same runtime image loader standalone textures
        // use, compressed to the target's codec (BC7).
        let mut load_ctx = LoadContext::new(texture.asset_id);
        load_ctx.extension = Some("acaciadata".to_string());
        let image = acacia_image::ImageLoader
            .load(&bytes, &mut load_ctx)
            .expect("embedded texture loads as ATEX");
        assert_eq!(image.format, acacia_image::ImageFormat::Bc7);
        assert!(image.is_data_complete());

        // The co-emitted material references the freshly minted texture id.
        let material = result
            .outputs
            .iter()
            .find(|o| {
                o.subasset
                    .as_deref()
                    .map(|s| s.starts_with("material/"))
                    .unwrap_or(false)
            })
            .expect("material emitted");
        assert!(
            material.dependencies.contains(&texture.asset_id),
            "material must depend on the ATEX texture sub-asset"
        );
        let bytes = fs::read(&material.output_path).expect("read material artifact");
        let envelope =
            acacia_binary::binary_value::decode(&bytes).expect("decode material artifact");
        assert_eq!(
            envelope
                .get("albedo_texture")
                .and_then(acacia_binary::Value::as_str),
            Some(texture.asset_id.to_string().as_str()),
            "material must reference the ATEX texture id"
        );

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
