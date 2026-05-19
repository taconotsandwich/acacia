use acacia_asset::{AssetRegistryError, ImportContext, ImportResult, Importer};

/// Importer for FBX files.
///
/// Delegates to [`acacia_fbx::FbxImporter`], which extracts meshes, skeletons,
/// skins, animation clips, and materials into typed import outputs.
pub struct FbxImporter;

impl Importer for FbxImporter {
    fn extensions(&self) -> &[&str] {
        &["fbx"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        acacia_fbx::FbxImporter.import(ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ImporterRegistry;
    use acacia_asset::hash_file;
    use acacia_core::AssetId;
    use acacia_loader::{AssetLoader, AssetServer, HandleState, LoadContext};
    use std::fs;
    use std::path::Path;

    fn make_temp_dir(name: &str) -> std::path::PathBuf {
        let id = AssetId::new();
        let dir = std::env::temp_dir().join(format!("acacia-fbx-import-{name}-{id}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn node_start(buf: &mut Vec<u8>, name: &[u8], props: &[u8], num_props: u32) -> usize {
        let off = buf.len();
        buf.extend_from_slice(&[0u8; 4]);
        buf.extend_from_slice(&num_props.to_le_bytes());
        buf.extend_from_slice(&(props.len() as u32).to_le_bytes());
        buf.push(name.len() as u8);
        buf.extend_from_slice(name);
        buf.extend_from_slice(props);
        off
    }

    fn node_end_parent(buf: &mut Vec<u8>, off: usize) {
        buf.extend_from_slice(&[0u8; 13]);
        let end = buf.len() as u32;
        buf[off..off + 4].copy_from_slice(&end.to_le_bytes());
    }

    fn node_end_leaf(buf: &mut [u8], off: usize) {
        let end = buf.len() as u32;
        buf[off..off + 4].copy_from_slice(&end.to_le_bytes());
    }

    fn prop_i32(val: i32) -> Vec<u8> {
        let mut p = vec![b'I'];
        p.extend_from_slice(&val.to_le_bytes());
        p
    }

    fn prop_i64(val: i64) -> Vec<u8> {
        let mut p = vec![b'L'];
        p.extend_from_slice(&val.to_le_bytes());
        p
    }

    fn prop_string(s: &[u8]) -> Vec<u8> {
        let mut p = vec![b'S'];
        p.extend_from_slice(&(s.len() as u32).to_le_bytes());
        p.extend_from_slice(s);
        p
    }

    fn prop_f64_array(data: &[f64]) -> Vec<u8> {
        let mut p = vec![b'd'];
        p.extend_from_slice(&(data.len() as u32).to_le_bytes());
        p.extend_from_slice(&0u32.to_le_bytes());
        p.extend_from_slice(&((data.len() * 8) as u32).to_le_bytes());
        for &v in data {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p
    }

    fn prop_i32_array(data: &[i32]) -> Vec<u8> {
        let mut p = vec![b'i'];
        p.extend_from_slice(&(data.len() as u32).to_le_bytes());
        p.extend_from_slice(&0u32.to_le_bytes());
        p.extend_from_slice(&((data.len() * 4) as u32).to_le_bytes());
        for &v in data {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p
    }

    fn concat_props(props: &[Vec<u8>]) -> Vec<u8> {
        props.iter().flat_map(|p| p.iter().copied()).collect()
    }

    fn build_triangle_fbx() -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"Kaydara FBX Binary  \0");
        buf.extend_from_slice(&[0x1a, 0x00]);
        buf.extend_from_slice(&7400u32.to_le_bytes());

        let docs_off = node_start(&mut buf, b"Documents", &[], 0);
        let count_off = node_start(&mut buf, b"Count", &prop_i32(1), 1);
        node_end_leaf(&mut buf, count_off);
        let doc_props = concat_props(&[prop_i64(1000), prop_string(b""), prop_string(b"Scene")]);
        let doc_off = node_start(&mut buf, b"Document", &doc_props, 3);
        let root_off = node_start(&mut buf, b"RootNode", &prop_i64(0), 1);
        node_end_leaf(&mut buf, root_off);
        node_end_parent(&mut buf, doc_off);
        node_end_parent(&mut buf, docs_off);

        let conn_off = node_start(&mut buf, b"Connections", &[], 0);
        node_end_leaf(&mut buf, conn_off);

        let objects_off = node_start(&mut buf, b"Objects", &[], 0);
        let geo_props = concat_props(&[
            prop_i64(1),
            prop_string(b"Triangle\x00\x01Geometry"),
            prop_string(b"Mesh"),
        ]);
        let geo_off = node_start(&mut buf, b"Geometry", &geo_props, 3);
        let vertices = prop_f64_array(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        let vertices_off = node_start(&mut buf, b"Vertices", &vertices, 1);
        node_end_leaf(&mut buf, vertices_off);
        let indices = prop_i32_array(&[0, 1, -3]);
        let indices_off = node_start(&mut buf, b"PolygonVertexIndex", &indices, 1);
        node_end_leaf(&mut buf, indices_off);
        node_end_parent(&mut buf, geo_off);
        node_end_parent(&mut buf, objects_off);

        buf.extend_from_slice(&[0u8; 13]);

        let content_len = buf.len() - 27;
        let pad = (16 - (content_len % 16)) % 16;
        buf.extend_from_slice(&vec![0u8; pad]);
        buf.extend_from_slice(&[0u8; 4]);
        buf.extend_from_slice(&[0u8; 4]);
        buf.extend_from_slice(&[0u8; 120]);
        buf.extend_from_slice(&[
            0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7,
            0x26, 0x7e,
        ]);
        buf
    }

    #[test]
    fn import_pipeline_imports_fbx_to_canonical_mesh_cache() {
        let asset_dir = make_temp_dir("assets");
        let cache_dir = make_temp_dir("cache");
        let models_dir = asset_dir.join("models");
        fs::create_dir_all(&models_dir).expect("create models dir");
        let source = models_dir.join("triangle.fbx");
        fs::write(&source, build_triangle_fbx()).expect("write fbx");

        let registry = ImporterRegistry::with_defaults();
        let mut pipeline = registry.into_pipeline(&asset_dir, &cache_dir);
        let asset_id = pipeline.import_file(&source).expect("import fbx");

        let cache_path = cache_dir.join(format!("{asset_id}.bin"));
        assert!(
            cache_path.exists(),
            "FBX import must write canonical cache file"
        );
        let manifest_entry = pipeline
            .manifest()
            .get(asset_id)
            .expect("manifest entry should be recorded");
        assert_eq!(manifest_entry.output_hash, hash_file(&cache_path).unwrap());
        assert!(manifest_entry.dependencies.is_empty());

        let bytes = fs::read(&cache_path).expect("read cached mesh");
        let mut load_ctx = LoadContext::new(asset_id);
        let mesh = acacia_mesh::MeshLoader
            .load(&bytes, &mut load_ctx)
            .expect("cached FBX mesh should load");
        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.index_count(), 3);
        assert_eq!(mesh.positions[0], [0.0, 0.0, 0.0]);
        assert_eq!(mesh.positions[1], [1.0, 0.0, 0.0]);
        assert_eq!(mesh.positions[2], [0.0, 1.0, 0.0]);

        let mut server = AssetServer::new();
        server.register_loader(acacia_mesh::MeshLoader);
        let handle = server.load_from_bytes::<acacia_mesh::Mesh>(asset_id, &bytes);
        assert_eq!(handle.state(), HandleState::Loaded);
        let loaded_mesh = handle.get().expect("runtime mesh should be loaded");
        assert_eq!(loaded_mesh.vertex_count(), 3);

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn direct_import_reports_bin_output_path() {
        let asset_dir = make_temp_dir("direct-assets");
        let cache_dir = make_temp_dir("direct-cache");
        let source = asset_dir.join("triangle.fbx");
        fs::write(&source, build_triangle_fbx()).expect("write fbx");

        let mut ctx = ImportContext {
            asset_id: AssetId::new(),
            source_path: source.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: std::collections::HashMap::new(),
        };
        let result = FbxImporter.import(&mut ctx).expect("import fbx");
        assert!(Path::new(&result.output_path).exists());
        assert!(result.output_path.ends_with(".bin"));

        fs::remove_dir_all(&asset_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
