use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, ImportValidateSettingsRequest, Importer, ImporterMetadata,
};

/// Importer for Wavefront OBJ files.
///
/// Delegates to [`acacia_obj::ObjImporter`], which parses `.obj` geometry with
/// ufbx, resolves the companion `.mtl` and its texture maps, and emits assets
/// through the shared model-import pipeline. An
/// [`AtexTextureEncoder`](crate::atex_texture_encoder::AtexTextureEncoder) is
/// injected so a model's textures are compressed through the same ATEX pipeline
/// standalone image files get, keyed to the exact import target.
pub struct ObjImporter;

impl Importer for ObjImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "obj",
            acacia_obj::OBJ_IMPORTER_ALGORITHM,
            "acacia-import-obj",
            ["obj"],
            ImportStage::Aggregate,
        )
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let encoder = crate::atex_texture_encoder::AtexTextureEncoder::from_target(ctx.target());
        acacia_obj::ObjImporter.import_with_encoder(ctx, &encoder)
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_model_import::model_import_settings_schema(acacia_obj::model_import_capabilities())
    }

    fn validate_settings(
        &self,
        request: &ImportValidateSettingsRequest,
    ) -> Result<(), AssetRegistryError> {
        acacia_model_import::decode_model_import_settings(
            &request.settings,
            acacia_obj::model_import_capabilities(),
        )?;
        Ok(())
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        acacia_obj::ObjImporter.analyze(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use image::{ExtendedColorType, ImageEncoder};
    use std::fs;
    use std::path::PathBuf;

    fn make_temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("acacia-obj-test-{}", AssetId::new()));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    /// A varied 4x4 RGBA PNG so BC7 exercises a real block rather than the
    /// single-colour fast path.
    fn tiny_png() -> Vec<u8> {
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

    const CUBE_OBJ: &str = "mtllib cube.mtl\n\
o CubeObject\n\
v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 1 1 1\nv 0 1 1\n\
vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
usemtl RedMaterial\n\
f 1/1 2/2 3/3 4/4\nf 5/1 6/2 7/3 8/4\nf 1/1 2/2 6/3 5/4\n\
f 4/1 3/2 7/3 8/4\nf 1/1 4/2 8/3 5/4\nf 2/1 3/2 7/3 6/4\n";

    const CUBE_MTL: &str = "newmtl RedMaterial\nKd 0.8 0.1 0.1\nmap_Kd diffuse.png\n";

    #[test]
    fn extensions_include_obj() {
        assert_eq!(ObjImporter.metadata().extensions, &["obj"]);
        assert_eq!(ObjImporter.metadata().id, "obj");
    }

    /// The `.mtl`'s diffuse map is compressed to an ATEX container through the
    /// injected encoder, mirroring the glTF wrapper's embedded-texture path.
    #[test]
    fn obj_texture_is_compressed_to_atex_through_wrapper() {
        use acacia_loader::{AssetLoader, LoadContext};

        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();
        fs::write(source_dir.join("cube.obj"), CUBE_OBJ).expect("write obj");
        fs::write(source_dir.join("cube.mtl"), CUBE_MTL).expect("write mtl");
        fs::write(source_dir.join("diffuse.png"), tiny_png()).expect("write png");

        let source = source_dir.join("cube.obj");
        let ctx = crate::test_support::execute_request_for(
            AssetId::new(),
            source.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            source_dir.to_string_lossy().to_string(),
            ObjImporter.settings_schema().defaults(),
            acacia_asset::ImportTarget::standard("macos", acacia_asset::ImportRole::Client)
                .unwrap(),
        );
        let result = ObjImporter.execute(&ctx).expect("obj import");

        // The diffuse map is emitted as an ATEX subasset whose fragment selects
        // the baked-data loader rather than retaining the source PNG.
        let texture = result
            .outputs
            .iter()
            .find(|output| output.subasset.as_deref() == Some("texture/0.acaciadata"))
            .expect("diffuse texture emitted at texture/0.acaciadata");
        assert_eq!(texture.type_name, "acacia.image.texture");

        let bytes = fs::read(&texture.output_path).expect("read texture sub-asset");
        assert_eq!(
            &bytes[..4],
            b"ATEX",
            "texture must be an ATEX container, not raw PNG"
        );

        // It loads through the runtime image loader, compressed to the target's
        // codec (BC7).
        let mut load_ctx = LoadContext::new(texture.asset_id);
        load_ctx.extension = Some("acaciadata".to_string());
        let image = acacia_image::ImageLoader
            .load(&bytes, &mut load_ctx)
            .expect("texture loads as ATEX");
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
