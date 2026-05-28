use std::path::PathBuf;

use acacia_asset::{GroupCompression, GroupFile, GroupPacker};
use acacia_core::AssetId;
use acacia_image::{Image, ImageLoader};
use acacia_loader::catalog::{CatalogEntry, Compression, GroupDescriptor, GroupId, TomlCatalog};
use acacia_loader::handle::HandleState;
use acacia_loader::server::{AssetEvent, AssetServer};
use acacia_loader::{BinaryCatalog, DevelopmentCatalog, DevelopmentProvider, LocalProvider};
use acacia_mesh::{encode_mesh, BoundingBox, Mesh, MeshLoader, VertexFormat};
use acacia_shader::{Shader, ShaderLoader};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn sample_mesh() -> Mesh {
    let uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
        uvs: uvs.clone(),
        uv_sets: vec![uvs],
        colors: Vec::new(),
        tangents: vec![[1.0, 0.0, 0.0, 1.0]; 3],
        indices: vec![0, 1, 2],
        bounds: BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 1.0, 0.0],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

fn minimal_2x2_png() -> Vec<u8> {
    let mut buf = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(std::io::Cursor::new(&mut buf));
    use image::ImageEncoder;
    let data: [u8; 16] = [
        255, 0, 0, 255, // (0,0) red
        0, 255, 0, 255, // (1,0) green
        0, 0, 255, 255, // (0,1) blue
        255, 255, 0, 255, // (1,1) yellow
    ];
    encoder
        .write_image(&data, 2, 2, image::ExtendedColorType::Rgba8)
        .expect("encode failed");
    buf
}

const SAMPLE_WGSL: &str = r#"// Basic shader
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}
"#;

fn temp_dir_unique(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "acacia-integ-{}-{}-{}",
        name,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("failed to create temp dir");
    dir
}

fn wait_for_handle_loaded<T: acacia_core::Asset>(handle: &acacia_loader::Handle<T>) {
    let start = std::time::Instant::now();
    loop {
        let state = handle.state();
        if state == HandleState::Loaded {
            return;
        }
        if state == HandleState::Failed {
            panic!(
                "handle entered Failed state: {:?}",
                handle.error().map(|e| e.to_string())
            );
        }
        if start.elapsed() > std::time::Duration::from_secs(10) {
            panic!("timed out waiting for handle to load (state: {:?})", state);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

// ---------------------------------------------------------------------------
// Test 1: full_round_trip_pack_catalog_load
// ---------------------------------------------------------------------------

#[test]
fn full_round_trip_pack_catalog_load() {
    // 1. Create assets
    let mesh = sample_mesh();
    let mesh_bytes = encode_mesh(&mesh);

    let png_bytes = minimal_2x2_png();

    let shader_bytes = SAMPLE_WGSL.as_bytes().to_vec();

    // 2. Assign AssetIds
    let mesh_id = AssetId::new();
    let image_id = AssetId::new();
    let shader_id = AssetId::new();

    // 3. Pack all three into a content group.
    //    Use GroupCompression::None because the AssetServer's load path does not
    //    decompress provider output (decompression lives in GroupFile::extract,
    //    which is used by the import pipeline, not the runtime load path).
    let mut packer = GroupPacker::new(GroupCompression::None);
    packer.add(mesh_id, mesh_bytes.clone());
    packer.add(image_id, png_bytes.clone());
    packer.add(shader_id, shader_bytes.clone());
    let group_data = packer.pack();

    // 4. Parse the group file to get the actual offsets written by the packer
    let group_file = GroupFile::from_bytes(&group_data).expect("failed to parse group file");
    let records = group_file.records();
    assert_eq!(records.len(), 3);

    // Verify extraction works at the GroupFile level first
    let extracted_mesh = group_file.extract(mesh_id).expect("mesh extraction failed");
    assert_eq!(extracted_mesh, mesh_bytes);
    let extracted_png = group_file
        .extract(image_id)
        .expect("image extraction failed");
    assert_eq!(extracted_png, png_bytes);
    let extracted_shader = group_file
        .extract(shader_id)
        .expect("shader extraction failed");
    assert_eq!(extracted_shader, shader_bytes);

    // 5. Build CatalogEntries that match the records' absolute offsets.
    //    LocalProvider reads the entire file and slices at offset..offset+compressed_size.
    //    GroupPacker writes offsets as absolute file offsets (header + records + data_offset).
    let group_id = GroupId(1);

    let mesh_record = records.iter().find(|r| r.asset_id == mesh_id).unwrap();
    let image_record = records.iter().find(|r| r.asset_id == image_id).unwrap();
    let shader_record = records.iter().find(|r| r.asset_id == shader_id).unwrap();

    let entries = vec![
        CatalogEntry {
            asset_id: mesh_id,
            type_name: "Mesh".to_string(),
            content_group: group_id,
            offset: mesh_record.offset,
            compressed_size: mesh_record.compressed_size,
            uncompressed_size: mesh_record.uncompressed_size,
            dependencies: vec![],
            keys: vec!["meshes/triangle.mesh".to_string()],
            labels: vec!["level_1".to_string()],
        },
        CatalogEntry {
            asset_id: image_id,
            type_name: "Image".to_string(),
            content_group: group_id,
            offset: image_record.offset,
            compressed_size: image_record.compressed_size,
            uncompressed_size: image_record.uncompressed_size,
            dependencies: vec![],
            keys: vec!["textures/test.png".to_string()],
            labels: vec!["level_1".to_string()],
        },
        CatalogEntry {
            asset_id: shader_id,
            type_name: "Shader".to_string(),
            content_group: group_id,
            offset: shader_record.offset,
            compressed_size: shader_record.compressed_size,
            uncompressed_size: shader_record.uncompressed_size,
            dependencies: vec![],
            keys: vec!["shaders/basic.wgsl".to_string()],
            labels: vec!["level_1".to_string()],
        },
    ];

    let groups = vec![GroupDescriptor {
        id: group_id,
        file: "group_0.bin".to_string(),
        compression: Compression::None,
        always_loaded: false,
    }];

    // 6. Generate a BinaryCatalog and write it + the group file to disk
    let catalog_bytes = BinaryCatalog::encode(&entries, &groups);
    let catalog =
        BinaryCatalog::from_bytes(&catalog_bytes).expect("failed to parse binary catalog");

    let tmp = temp_dir_unique("round-trip");
    let group_path = tmp.join("group_0.bin");
    std::fs::write(&group_path, &group_data).expect("failed to write group file");

    // 7. Create an AssetServer with all three loaders
    let mut server = AssetServer::new();
    server.register_loader(MeshLoader);
    server.register_loader(ImageLoader);
    server.register_loader(ShaderLoader);

    // 8. Create a LocalProvider pointing at the tempdir
    let provider = LocalProvider::new(&tmp);

    // 9-10. Add catalog and provider to the server
    server.add_catalog(catalog);
    server.add_provider(provider);

    // 11. Load each asset by ID
    let mesh_handle = server.load::<Mesh>(mesh_id);
    let image_handle = server.load::<Image>(image_id);
    let shader_handle = server.load::<Shader>(shader_id);

    // 12. Wait for async completion
    wait_for_handle_loaded(&mesh_handle);
    wait_for_handle_loaded(&image_handle);
    wait_for_handle_loaded(&shader_handle);

    // 13. Verify the Mesh
    let loaded_mesh = mesh_handle.get().expect("mesh should be loaded");
    assert_eq!(loaded_mesh.vertex_count(), 3);
    assert_eq!(loaded_mesh.positions, mesh.positions);
    assert_eq!(loaded_mesh.normals, mesh.normals);
    assert_eq!(loaded_mesh.uvs, mesh.uvs);
    assert_eq!(loaded_mesh.indices, mesh.indices);
    assert_eq!(loaded_mesh.vertex_format, VertexFormat::PositionNormalUv);

    // 14. Verify the Image
    let loaded_image = image_handle.get().expect("image should be loaded");
    assert_eq!(loaded_image.width, 2);
    assert_eq!(loaded_image.height, 2);
    assert_eq!(loaded_image.data.len(), 16); // 2x2 RGBA8

    // 15. Verify the Shader
    let loaded_shader = shader_handle.get().expect("shader should be loaded");
    assert_eq!(loaded_shader.entry_points, vec!["vs_main", "fs_main"]);
    assert_eq!(loaded_shader.name, "Basic shader");

    // Verify events were emitted
    let events = server.drain_events();
    assert_eq!(events.len(), 3);
    let loaded_ids: Vec<AssetId> = events
        .iter()
        .filter_map(|e| match e {
            AssetEvent::Loaded { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert!(loaded_ids.contains(&mesh_id));
    assert!(loaded_ids.contains(&image_id));
    assert!(loaded_ids.contains(&shader_id));

    // Also test loading by key
    let mesh_by_key = server
        .load_key::<Mesh>("meshes/triangle.mesh")
        .expect("key lookup should succeed");
    assert_eq!(mesh_by_key.id(), mesh_id);
    assert_eq!(mesh_by_key.state(), HandleState::Loaded);

    // Cleanup
    let _ = std::fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// Test 2: development_catalog_provider_flow
// ---------------------------------------------------------------------------

#[test]
fn development_catalog_provider_flow() {
    let cache_dir = temp_dir_unique("editor-flow");

    // 1. Write raw asset bytes to individual files in the cache directory
    let mesh = sample_mesh();
    let mesh_bytes = encode_mesh(&mesh);
    std::fs::write(cache_dir.join("triangle.mesh"), &mesh_bytes)
        .expect("failed to write mesh cache");

    let png_bytes = minimal_2x2_png();
    std::fs::write(cache_dir.join("test.png"), &png_bytes).expect("failed to write image cache");

    let shader_bytes = SAMPLE_WGSL.as_bytes();
    std::fs::write(cache_dir.join("basic.wgsl"), shader_bytes)
        .expect("failed to write shader cache");

    // 2. Create an DevelopmentCatalog, register each asset
    let mesh_id = AssetId::new();
    let image_id = AssetId::new();
    let shader_id = AssetId::new();

    let mut development_catalog = DevelopmentCatalog::new();
    development_catalog.register(
        mesh_id,
        "Mesh",
        "triangle.mesh",
        Some("meshes/triangle.mesh"),
    );
    development_catalog.register(image_id, "Image", "test.png", Some("textures/test.png"));
    development_catalog.register(
        shader_id,
        "Shader",
        "basic.wgsl",
        Some("shaders/basic.wgsl"),
    );

    // 3. Create an DevelopmentProvider pointing at the cache dir
    let development_provider = DevelopmentProvider::new(&cache_dir);

    // 4. Create an AssetServer with loaders, add the catalog and provider
    let mut server = AssetServer::new();
    server.register_loader(MeshLoader);
    server.register_loader(ImageLoader);
    server.register_loader(ShaderLoader);
    server.add_catalog(development_catalog);
    server.add_provider(development_provider);

    // 5. Load assets by key
    let mesh_handle = server
        .load_key::<Mesh>("meshes/triangle.mesh")
        .expect("mesh key should resolve");
    let image_handle = server
        .load_key::<Image>("textures/test.png")
        .expect("image key should resolve");
    let shader_handle = server
        .load_key::<Shader>("shaders/basic.wgsl")
        .expect("shader key should resolve");

    wait_for_handle_loaded(&mesh_handle);
    wait_for_handle_loaded(&image_handle);
    wait_for_handle_loaded(&shader_handle);

    // Verify mesh
    let loaded_mesh = mesh_handle.get().expect("mesh should be loaded");
    assert_eq!(loaded_mesh.vertex_count(), 3);
    assert_eq!(loaded_mesh.positions, mesh.positions);

    // Verify image
    let loaded_image = image_handle.get().expect("image should be loaded");
    assert_eq!(loaded_image.width, 2);
    assert_eq!(loaded_image.height, 2);

    // Verify shader
    let loaded_shader = shader_handle.get().expect("shader should be loaded");
    assert_eq!(loaded_shader.entry_points, vec!["vs_main", "fs_main"]);

    // Cleanup
    let _ = std::fs::remove_dir_all(&cache_dir);
}

// ---------------------------------------------------------------------------
// Test 3: toml_and_binary_catalog_agree
// ---------------------------------------------------------------------------

#[test]
fn toml_and_binary_catalog_agree() {
    use acacia_loader::catalog::Catalog;

    let id1 = AssetId::new();
    let id2 = AssetId::new();
    let id3 = AssetId::new();

    let entries = vec![
        CatalogEntry {
            asset_id: id1,
            type_name: "Mesh".to_string(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: 1024,
            uncompressed_size: 2048,
            dependencies: vec![id2],
            keys: vec!["meshes/hero.mesh".to_string()],
            labels: vec!["level_1".to_string(), "shared".to_string()],
        },
        CatalogEntry {
            asset_id: id2,
            type_name: "Image".to_string(),
            content_group: GroupId(1),
            offset: 1024,
            compressed_size: 512,
            uncompressed_size: 512,
            dependencies: vec![],
            keys: vec!["textures/hero.png".to_string()],
            labels: vec!["level_1".to_string(), "level_2".to_string()],
        },
        CatalogEntry {
            asset_id: id3,
            type_name: "Shader".to_string(),
            content_group: GroupId(2),
            offset: 0,
            compressed_size: 256,
            uncompressed_size: 256,
            dependencies: vec![],
            keys: vec!["shaders/basic.wgsl".to_string()],
            labels: vec!["shared".to_string()],
        },
    ];

    let groups = vec![
        GroupDescriptor {
            id: GroupId(1),
            file: "group_0.bin".to_string(),
            compression: Compression::Lz4,
            always_loaded: false,
        },
        GroupDescriptor {
            id: GroupId(2),
            file: "group_1.bin".to_string(),
            compression: Compression::None,
            always_loaded: false,
        },
    ];

    // Build BinaryCatalog via generate_catalog -> from_bytes
    let binary_bytes = acacia_loader::generate_catalog(&entries, &groups);
    let binary = BinaryCatalog::from_bytes(&binary_bytes).expect("binary catalog parse failed");

    // Build TomlCatalog from the same data by constructing TOML manually
    let toml_str = {
        let mut s = String::new();
        for g in &groups {
            let comp = match g.compression {
                Compression::None => "none",
                Compression::Lz4 => "lz4",
                Compression::Zstd => "zstd",
            };
            s.push_str(&format!(
                "[[groups]]\nid = {}\nfile = \"{}\"\ncompression = \"{}\"\n\n",
                g.id.0, g.file, comp
            ));
        }
        for e in &entries {
            s.push_str(&format!(
                "[[entries]]\nasset_id = \"{}\"\ntype_name = \"{}\"\ncontent_group = {}\noffset = {}\ncompressed_size = {}\nuncompressed_size = {}\n",
                e.asset_id,
                e.type_name,
                e.content_group.0,
                e.offset,
                e.compressed_size,
                e.uncompressed_size,
            ));
            if !e.dependencies.is_empty() {
                let deps: Vec<String> = e
                    .dependencies
                    .iter()
                    .map(|d| format!("\"{}\"", d))
                    .collect();
                s.push_str(&format!("dependencies = [{}]\n", deps.join(", ")));
            }
            if !e.keys.is_empty() {
                let ks: Vec<String> = e.keys.iter().map(|k| format!("\"{}\"", k)).collect();
                s.push_str(&format!("keys = [{}]\n", ks.join(", ")));
            }
            if !e.labels.is_empty() {
                let ls: Vec<String> = e.labels.iter().map(|l| format!("\"{}\"", l)).collect();
                s.push_str(&format!("labels = [{}]\n", ls.join(", ")));
            }
            s.push('\n');
        }
        s
    };

    let toml_catalog = TomlCatalog::from_toml(&toml_str).expect("toml catalog parse failed");

    // Verify resolve_id returns the same results
    for entry in &entries {
        let b = binary
            .resolve_id(entry.asset_id)
            .expect("binary: id not found");
        let t = toml_catalog
            .resolve_id(entry.asset_id)
            .expect("toml: id not found");
        assert_eq!(b.asset_id, t.asset_id);
        assert_eq!(b.type_name, t.type_name);
        assert_eq!(b.content_group, t.content_group);
        assert_eq!(b.offset, t.offset);
        assert_eq!(b.compressed_size, t.compressed_size);
        assert_eq!(b.uncompressed_size, t.uncompressed_size);
        assert_eq!(b.dependencies, t.dependencies);
        assert_eq!(b.keys, t.keys);
        assert_eq!(b.labels, t.labels);
    }

    // Verify resolve_key returns the same results
    for key in &[
        "meshes/hero.mesh",
        "textures/hero.png",
        "shaders/basic.wgsl",
    ] {
        let b = binary.resolve_key(key).expect("binary: key not found");
        let t = toml_catalog.resolve_key(key).expect("toml: key not found");
        assert_eq!(b.asset_id, t.asset_id);
        assert_eq!(b.type_name, t.type_name);
    }

    // Verify resolve_label returns the same results
    for label in &["level_1", "level_2", "shared"] {
        let b_entries = binary.resolve_label(label);
        let t_entries = toml_catalog.resolve_label(label);
        assert_eq!(
            b_entries.len(),
            t_entries.len(),
            "label '{}' count mismatch",
            label
        );

        let mut b_ids: Vec<AssetId> = b_entries.iter().map(|e| e.asset_id).collect();
        let mut t_ids: Vec<AssetId> = t_entries.iter().map(|e| e.asset_id).collect();
        b_ids.sort_by_key(|id| id.uuid());
        t_ids.sort_by_key(|id| id.uuid());
        assert_eq!(b_ids, t_ids, "label '{}' ids mismatch", label);
    }

    // Verify group_descriptor returns the same results
    for group in &groups {
        let b = binary
            .group_descriptor(group.id)
            .expect("binary: group not found");
        let t = toml_catalog
            .group_descriptor(group.id)
            .expect("toml: group not found");
        assert_eq!(b.id, t.id);
        assert_eq!(b.file, t.file);
        assert_eq!(b.compression, t.compression);
    }

    // Verify missing lookups agree
    let missing_id = AssetId::new();
    assert!(binary.resolve_id(missing_id).is_none());
    assert!(toml_catalog.resolve_id(missing_id).is_none());

    assert!(binary.resolve_key("nonexistent").is_none());
    assert!(toml_catalog.resolve_key("nonexistent").is_none());

    assert!(binary.resolve_label("nonexistent").is_empty());
    assert!(toml_catalog.resolve_label("nonexistent").is_empty());

    assert!(binary.group_descriptor(GroupId(999)).is_none());
    assert!(toml_catalog.group_descriptor(GroupId(999)).is_none());
}

// ---------------------------------------------------------------------------
// Test 4: app_integration_with_all_plugins
// ---------------------------------------------------------------------------

#[test]
fn app_integration_with_all_plugins() {
    use acacia_app::App;
    use acacia_loader::AssetLoaderPlugin;

    // 1. Create an App
    let mut app = App::new();

    // 2. Add AssetLoaderPlugin
    app.add_plugin(AssetLoaderPlugin);

    // 3. Register MeshLoader, ImageLoader, ShaderLoader on the AssetServer resource
    {
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(MeshLoader);
        server.register_loader(ImageLoader);
        server.register_loader(ShaderLoader);
    }

    // 4. Load a mesh from bytes via load_from_bytes
    let mesh = sample_mesh();
    let mesh_bytes = encode_mesh(&mesh);
    let mesh_id = AssetId::new();

    let handle = {
        let server = app.world.resource::<AssetServer>();
        server.load_from_bytes::<Mesh>(mesh_id, &mesh_bytes)
    };

    // 5. Verify the handle is Loaded immediately (sync path)
    assert_eq!(handle.state(), HandleState::Loaded);
    let loaded_mesh = handle.get().expect("mesh should be loaded");
    assert_eq!(loaded_mesh.vertex_count(), 3);
    assert_eq!(loaded_mesh.positions, mesh.positions);

    // 6. Run app.update() twice to process events through the command pipeline
    app.update();
    app.update();

    // 7. Verify AssetEvent::Loaded was emitted via the ECS event system
    let events = app.world.read_events::<AssetEvent>().unwrap();
    assert_eq!(events.len(), 1);
    assert!(matches!(&events[0], AssetEvent::Loaded { id, .. } if *id == mesh_id));

    // Also test image and shader through the App pipeline
    let png_bytes = minimal_2x2_png();
    let image_id = AssetId::new();
    let image_handle = {
        let server = app.world.resource::<AssetServer>();
        server.load_from_bytes::<Image>(image_id, &png_bytes)
    };
    assert_eq!(image_handle.state(), HandleState::Loaded);
    assert_eq!(image_handle.get().unwrap().width, 2);

    let shader_id = AssetId::new();
    let shader_handle = {
        let server = app.world.resource::<AssetServer>();
        server.load_from_bytes::<Shader>(shader_id, SAMPLE_WGSL.as_bytes())
    };
    assert_eq!(shader_handle.state(), HandleState::Loaded);
    assert_eq!(
        shader_handle.get().unwrap().entry_points,
        vec!["vs_main", "fs_main"]
    );

    // Two more updates to flush the image and shader events
    app.update();
    app.update();

    let events = app.world.read_events::<AssetEvent>().unwrap();
    assert_eq!(events.len(), 2);
    let loaded_ids: Vec<AssetId> = events
        .iter()
        .filter_map(|e| match e {
            AssetEvent::Loaded { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert!(loaded_ids.contains(&image_id));
    assert!(loaded_ids.contains(&shader_id));
}
