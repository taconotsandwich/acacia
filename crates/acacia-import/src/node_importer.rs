//! `.acacia` node/prefab importer.
//!
//! Source format: a UTF-8 ACND TOML document (`acacia_node::NodeFile`)
//! consumed at runtime by the node loader. The startup scene under
//! `assets/scenes/` is packed separately by the CLI's `step_pack_nodes`;
//! this importer additionally makes every `.acacia` file catalog-loadable so
//! `World.Spawn(AssetRef<NodeAsset>)` can resolve project prefabs by path.
//!
//! Like the UI document importer, this keeps the import dumb: copy the source
//! bytes through to the cache and tag the catalog entry with the `Node`
//! `type_name` so the runtime catalog routes the file to the node loader.

use std::fs;
use std::path::Path;

use acacia_asset::{hash_file, AssetRegistryError, ImportContext, ImportResult, Importer};

pub const NODE_IMPORTER_VERSION: &str = "1";

pub struct NodeImporter;

impl Importer for NodeImporter {
    fn extensions(&self) -> &[&str] {
        &["acacia"]
    }

    fn version(&self) -> &'static str {
        NODE_IMPORTER_VERSION
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);

        let output_path_str = ctx.cache_path(ctx.asset_id);
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

        let output_hash = hash_file(&output_path)?;

        Ok(ImportResult::single(
            ctx.asset_id,
            "Node",
            output_path.to_string_lossy().to_string(),
            output_hash,
            std::mem::take(&mut ctx.dependencies),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::ImportContext;
    use acacia_core::AssetId;
    use std::collections::HashMap;

    fn make_ctx(cache_dir: &Path, source: &Path) -> ImportContext {
        ImportContext {
            asset_id: AssetId::new(),
            source_path: source.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: HashMap::new(),
            input_files: Vec::new(),
            active_profile: Default::default(),
        }
    }

    fn temp() -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "node-importer-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }

    #[test]
    fn passes_through_acacia_bytes_and_tags_node() {
        let asset_dir = temp();
        let cache_dir = temp();
        let source = asset_dir.join("player.acacia");
        let toml = b"[header]\nid = \"00000000-0000-0000-0000-000000000000\"\n";
        fs::write(&source, toml).expect("write source");

        let mut ctx = make_ctx(&cache_dir, &source);
        let result = match NodeImporter.import(&mut ctx) {
            Ok(r) => r,
            Err(err) => panic!("import failed: {err}"),
        };
        let output = &result.outputs[0];

        assert_eq!(output.type_name, "Node");
        let cached = fs::read(&output.output_path).expect("read cache");
        assert_eq!(cached.as_slice(), toml);

        let _ = fs::remove_dir_all(&asset_dir);
        let _ = fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn declares_acacia_extension() {
        let importer = NodeImporter;
        assert_eq!(importer.extensions(), &["acacia"]);
    }
}
