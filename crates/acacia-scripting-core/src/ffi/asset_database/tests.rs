use std::sync::atomic::Ordering;
use std::sync::Mutex;

use crate::status::StatusCode;

use super::{
    acacia_asset_db_delete, acacia_asset_db_find, acacia_asset_db_find_filtered,
    acacia_asset_db_get_dependencies, acacia_asset_db_get_dependents, acacia_asset_db_get_labels,
    acacia_asset_db_get_sub_folders, acacia_asset_db_id_to_path, acacia_asset_db_list_directory,
    acacia_asset_db_move, acacia_asset_db_path_to_id, acacia_asset_db_refresh,
    acacia_asset_db_rename, acacia_asset_db_set_labels, acacia_asset_db_start_batch,
    acacia_asset_db_stop_batch, set_project_assets_path, update_asset_database, BATCH_DEPTH,
    REFRESH_REQUESTED,
};

// All tests share the global STATE, so serialize them to prevent races.
static TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn find_with_empty_filter_returns_all() {
    let _guard = TEST_LOCK.lock().unwrap();
    update_asset_database(vec![
        ("id1".into(), "textures/ground.png".into()),
        ("id2".into(), "models/cube.glb".into()),
    ]);

    let mut len: i32 = 0;
    let ptr = unsafe { acacia_asset_db_find(std::ptr::null(), 0, &mut len) };
    assert!(len > 0);
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert!(json.contains("\"id1\""));
    assert!(json.contains("\"id2\""));

    update_asset_database(vec![]);
}

#[test]
fn find_with_filter_matches_substring() {
    let _guard = TEST_LOCK.lock().unwrap();
    update_asset_database(vec![
        ("id1".into(), "textures/ground.png".into()),
        ("id2".into(), "models/cube.glb".into()),
    ]);

    let filter = "textures";
    let mut len: i32 = 0;
    let ptr = unsafe { acacia_asset_db_find(filter.as_ptr(), filter.len() as i32, &mut len) };
    assert!(len > 0);
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert!(json.contains("\"id1\""));
    assert!(!json.contains("\"id2\""));

    update_asset_database(vec![]);
}

#[test]
fn id_to_path_found() {
    let _guard = TEST_LOCK.lock().unwrap();
    update_asset_database(vec![("abc-123".into(), "scenes/main.acacia".into())]);

    let id = "abc-123";
    let mut len: i32 = 0;
    let ptr = unsafe { acacia_asset_db_id_to_path(id.as_ptr(), id.len() as i32, &mut len) };
    assert!(!ptr.is_null());
    let path = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert_eq!(path, "scenes/main.acacia");

    update_asset_database(vec![]);
}

#[test]
fn id_to_path_not_found() {
    let _guard = TEST_LOCK.lock().unwrap();
    update_asset_database(vec![]);
    let id = "nonexistent";
    let mut len: i32 = 0;
    let ptr = unsafe { acacia_asset_db_id_to_path(id.as_ptr(), id.len() as i32, &mut len) };
    assert!(ptr.is_null());
    assert_eq!(len, 0);
}

#[test]
fn path_to_id_found() {
    let _guard = TEST_LOCK.lock().unwrap();
    update_asset_database(vec![("xyz-789".into(), "scripts/Player.cs".into())]);

    let path = "scripts/Player.cs";
    let mut len: i32 = 0;
    let ptr = unsafe { acacia_asset_db_path_to_id(path.as_ptr(), path.len() as i32, &mut len) };
    assert!(!ptr.is_null());
    let id = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert_eq!(id, "xyz-789");

    update_asset_database(vec![]);
}

#[test]
fn path_to_id_accepts_canonical_uri_path() {
    let _guard = TEST_LOCK.lock().unwrap();
    update_asset_database(vec![("xyz-789".into(), "textures\\ground.png".into())]);

    let path = "project://assets/textures/ground.png";
    let mut len: i32 = 0;
    let ptr = unsafe { acacia_asset_db_path_to_id(path.as_ptr(), path.len() as i32, &mut len) };
    assert!(!ptr.is_null());
    let id = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert_eq!(id, "xyz-789");

    update_asset_database(vec![]);
}

#[test]
fn delete_removes_file() {
    let _guard = TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join("acacia_test_delete");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("test.txt");
    std::fs::write(&file, "hello").unwrap();

    set_project_assets_path(dir.clone());

    let path = "test.txt";
    let status = unsafe { acacia_asset_db_delete(path.as_ptr(), path.len() as i32) };
    assert_eq!(status, StatusCode::Ok);
    assert!(!file.exists());

    let _ = std::fs::remove_dir_all(&dir);
    update_asset_database(vec![]);
}

#[test]
fn rename_changes_filename() {
    let _guard = TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join("acacia_test_rename");
    let _ = std::fs::create_dir_all(&dir);
    let old_file = dir.join("old.txt");
    std::fs::write(&old_file, "content").unwrap();

    set_project_assets_path(dir.clone());

    let old = "old.txt";
    let new_name = "new.txt";
    let status = unsafe {
        acacia_asset_db_rename(
            old.as_ptr(),
            old.len() as i32,
            new_name.as_ptr(),
            new_name.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert!(!old_file.exists());
    assert!(dir.join("new.txt").exists());

    let _ = std::fs::remove_dir_all(&dir);
    update_asset_database(vec![]);
}

#[test]
fn move_relocates_file() {
    let _guard = TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join("acacia_test_move");
    let _ = std::fs::create_dir_all(dir.join("sub"));
    let file = dir.join("file.txt");
    std::fs::write(&file, "data").unwrap();

    set_project_assets_path(dir.clone());

    let old = "file.txt";
    let new_path = "sub/file.txt";
    let status = unsafe {
        acacia_asset_db_move(
            old.as_ptr(),
            old.len() as i32,
            new_path.as_ptr(),
            new_path.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert!(!file.exists());
    assert!(dir.join("sub/file.txt").exists());

    let _ = std::fs::remove_dir_all(&dir);
    update_asset_database(vec![]);
}

#[test]
fn refresh_sets_flag() {
    let _guard = TEST_LOCK.lock().unwrap();
    REFRESH_REQUESTED.store(false, Ordering::SeqCst);
    let status = acacia_asset_db_refresh();
    assert_eq!(status, StatusCode::Ok);
    assert!(REFRESH_REQUESTED.load(Ordering::SeqCst));
    REFRESH_REQUESTED.store(false, Ordering::SeqCst);
}

#[test]
fn delete_traversal_attack_blocked() {
    let _guard = TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join("acacia_test_traversal");
    let _ = std::fs::create_dir_all(&dir);
    set_project_assets_path(dir.clone());

    let path = "../../../etc/passwd";
    let status = unsafe { acacia_asset_db_delete(path.as_ptr(), path.len() as i32) };
    assert_eq!(status, StatusCode::InvalidArgument);

    let _ = std::fs::remove_dir_all(&dir);
    update_asset_database(vec![]);
}

#[test]
fn invalid_utf8_asset_database_inputs_are_rejected() {
    let _guard = TEST_LOCK.lock().unwrap();
    let invalid = [0xffu8];
    let mut len: i32 = 123;

    let ptr = unsafe { acacia_asset_db_find(invalid.as_ptr(), invalid.len() as i32, &mut len) };
    assert!(ptr.is_null());
    assert_eq!(len, 0);

    let status = unsafe { acacia_asset_db_delete(invalid.as_ptr(), invalid.len() as i32) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn find_filtered_restricts_to_folders() {
    let _guard = TEST_LOCK.lock().unwrap();
    update_asset_database(vec![
        ("id1".into(), "textures/ground.png".into()),
        ("id2".into(), "models/cube.glb".into()),
        ("id3".into(), "textures/sky.png".into()),
    ]);

    let filter = "";
    let folders = r#"["textures/"]"#;
    let mut len: i32 = 0;
    let ptr = unsafe {
        acacia_asset_db_find_filtered(
            filter.as_ptr(),
            filter.len() as i32,
            folders.as_ptr(),
            folders.len() as i32,
            &mut len,
        )
    };
    assert!(len > 0);
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert!(json.contains("\"id1\""));
    assert!(json.contains("\"id3\""));
    assert!(!json.contains("\"id2\""));

    update_asset_database(vec![]);
}

#[test]
fn find_filtered_with_filter_and_folders() {
    let _guard = TEST_LOCK.lock().unwrap();
    update_asset_database(vec![
        ("id1".into(), "textures/ground.png".into()),
        ("id2".into(), "textures/sky.hdr".into()),
        ("id3".into(), "models/cube.glb".into()),
    ]);

    let filter = ".png";
    let folders = r#"["textures/"]"#;
    let mut len: i32 = 0;
    let ptr = unsafe {
        acacia_asset_db_find_filtered(
            filter.as_ptr(),
            filter.len() as i32,
            folders.as_ptr(),
            folders.len() as i32,
            &mut len,
        )
    };
    assert!(len > 0);
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert!(json.contains("\"id1\""));
    assert!(!json.contains("\"id2\""));
    assert!(!json.contains("\"id3\""));

    update_asset_database(vec![]);
}

#[test]
fn find_filtered_invalid_folders_json_returns_null() {
    let _guard = TEST_LOCK.lock().unwrap();
    update_asset_database(vec![("id1".into(), "textures/ground.png".into())]);

    let filter = "";
    let folders = "not json";
    let mut len: i32 = 123;
    let ptr = unsafe {
        acacia_asset_db_find_filtered(
            filter.as_ptr(),
            filter.len() as i32,
            folders.as_ptr(),
            folders.len() as i32,
            &mut len,
        )
    };

    assert!(ptr.is_null());
    assert_eq!(len, 0);
    update_asset_database(vec![]);
}

#[test]
fn get_dependencies_returns_empty() {
    let _guard = TEST_LOCK.lock().unwrap();
    let path = "textures/ground.png";
    let mut len: i32 = 0;
    let ptr =
        unsafe { acacia_asset_db_get_dependencies(path.as_ptr(), path.len() as i32, &mut len) };
    assert!(len > 0);
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert_eq!(json, "[]");
}

#[test]
fn get_dependents_returns_empty() {
    let _guard = TEST_LOCK.lock().unwrap();
    let path = "textures/ground.png";
    let mut len: i32 = 0;
    let ptr = unsafe { acacia_asset_db_get_dependents(path.as_ptr(), path.len() as i32, &mut len) };
    assert!(len > 0);
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert_eq!(json, "[]");
}

#[cfg(feature = "authoring")]
#[test]
fn dependency_queries_use_project_import_store_generation() {
    let _guard = TEST_LOCK.lock().unwrap();
    update_asset_database(vec![]);

    let project_dir = std::env::temp_dir().join("acacia_test_asset_db_deps");
    let assets_dir = project_dir.join("assets");
    let _ = std::fs::remove_dir_all(&project_dir);
    std::fs::create_dir_all(&assets_dir).unwrap();
    let target = acacia_asset::ImportTarget::default();

    let material_id = "550e8400-e29b-41d4-a716-446655440001";
    let texture_id = "550e8400-e29b-41d4-a716-446655440002";
    let material_asset_id = material_id.parse().unwrap();
    let texture_asset_id = texture_id.parse().unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(&project_dir).unwrap();
    *write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&format!(
        r#"
schema = 2

[[assets]]
id = "{material_id}"
path = "assets/materials/hero.mat"
key = "project://assets/materials/hero.mat"
type_name = "Material"
labels = []

[[assets]]
id = "{texture_id}"
path = "assets/textures/hero.png"
key = "project://assets/textures/hero.png"
type_name = "Texture"
labels = []

[assets.importer]
importer_id = "image"

[assets.importer.settings]
"#
    ))
    .unwrap();
    let savepoint = write.begin_savepoint(&target).unwrap();
    let material_output = savepoint.output_dir().join("material.data");
    let texture_output = savepoint.output_dir().join("texture.data");
    std::fs::write(&material_output, b"material").unwrap();
    std::fs::write(&texture_output, b"texture").unwrap();
    let prepared = savepoint
        .prepare(&[material_output.clone(), texture_output.clone()])
        .unwrap();
    let outputs = prepared
        .outputs()
        .map(|output| (output.store_path().to_owned(), output.sha256().to_owned()))
        .collect::<Vec<_>>();
    let texture_hash = outputs[1].1.clone();
    write
        .manifest_mut(&target)
        .upsert(acacia_asset::ImportRecord {
            source_path: "assets/materials/hero.mat".to_string(),
            importer_id: "test.material".to_string(),
            algorithm_version: "1".to_string(),
            input_fingerprint: "material".to_string(),
            fingerprint_inputs: vec![acacia_asset::FingerprintInput {
                path: "assets/materials/hero.mat".to_string(),
                content_hash: Some(acacia_asset::hash_bytes(b"material source")),
            }],
            dependency_snapshots: vec![acacia_asset::DependencySnapshot {
                asset_id: texture_asset_id,
                output_hash: Some(texture_hash.clone()),
            }],
            outputs: vec![acacia_asset::ManifestOutput {
                asset_id: material_asset_id,
                subasset: None,
                type_name: "Material".to_string(),
                output_path: outputs[0].0.clone(),
                output_hash: outputs[0].1.clone(),
                dependencies: vec![texture_asset_id],
            }],
        })
        .unwrap();
    write
        .manifest_mut(&target)
        .upsert(acacia_asset::ImportRecord {
            source_path: "assets/textures/hero.png".to_string(),
            importer_id: "test.texture".to_string(),
            algorithm_version: "1".to_string(),
            input_fingerprint: "texture".to_string(),
            fingerprint_inputs: vec![acacia_asset::FingerprintInput {
                path: "assets/textures/hero.png".to_string(),
                content_hash: Some(acacia_asset::hash_bytes(b"texture source")),
            }],
            dependency_snapshots: Vec::new(),
            outputs: vec![acacia_asset::ManifestOutput {
                asset_id: texture_asset_id,
                subasset: None,
                type_name: "Texture".to_string(),
                output_path: outputs[1].0.clone(),
                output_hash: outputs[1].1.clone(),
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();

    set_project_assets_path(assets_dir);

    let path = "materials/hero.mat";
    let mut len: i32 = 0;
    let ptr =
        unsafe { acacia_asset_db_get_dependencies(path.as_ptr(), path.len() as i32, &mut len) };
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert_eq!(json, "[\"textures/hero.png\"]");

    let path = "textures/hero.png";
    let mut len: i32 = 0;
    let ptr = unsafe { acacia_asset_db_get_dependents(path.as_ptr(), path.len() as i32, &mut len) };
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert_eq!(json, "[\"materials/hero.mat\"]");

    let _ = std::fs::remove_dir_all(&project_dir);
    update_asset_database(vec![]);
}

#[test]
fn labels_round_trip() {
    let _guard = TEST_LOCK.lock().unwrap();
    let path = "textures/ground.png";
    let labels = r#"["environment","terrain"]"#;

    let status = unsafe {
        acacia_asset_db_set_labels(
            path.as_ptr(),
            path.len() as i32,
            labels.as_ptr(),
            labels.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    let mut len: i32 = 0;
    let ptr = unsafe { acacia_asset_db_get_labels(path.as_ptr(), path.len() as i32, &mut len) };
    assert!(len > 0);
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert!(json.contains("\"environment\""));
    assert!(json.contains("\"terrain\""));

    // Clear labels
    let empty = "[]";
    let status = unsafe {
        acacia_asset_db_set_labels(
            path.as_ptr(),
            path.len() as i32,
            empty.as_ptr(),
            empty.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    let mut len2: i32 = 0;
    let ptr2 = unsafe { acacia_asset_db_get_labels(path.as_ptr(), path.len() as i32, &mut len2) };
    let json2 = unsafe { String::from_raw_parts(ptr2, len2 as usize, len2 as usize) };
    assert_eq!(json2, "[]");
}

#[test]
fn set_labels_rejects_empty_label_entries() {
    let _guard = TEST_LOCK.lock().unwrap();
    let path = "textures/ground.png";
    let labels = r#"["environment"," "]"#;

    let status = unsafe {
        acacia_asset_db_set_labels(
            path.as_ptr(),
            path.len() as i32,
            labels.as_ptr(),
            labels.len() as i32,
        )
    };

    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn batch_editing_depth() {
    let _guard = TEST_LOCK.lock().unwrap();
    BATCH_DEPTH.store(0, Ordering::SeqCst);
    REFRESH_REQUESTED.store(false, Ordering::SeqCst);

    let status = acacia_asset_db_start_batch();
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(BATCH_DEPTH.load(Ordering::SeqCst), 1);

    let status = acacia_asset_db_start_batch();
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(BATCH_DEPTH.load(Ordering::SeqCst), 2);

    let status = acacia_asset_db_stop_batch();
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(BATCH_DEPTH.load(Ordering::SeqCst), 1);
    assert!(!REFRESH_REQUESTED.load(Ordering::SeqCst));

    let status = acacia_asset_db_stop_batch();
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(BATCH_DEPTH.load(Ordering::SeqCst), 0);
    assert!(REFRESH_REQUESTED.load(Ordering::SeqCst));

    let status = acacia_asset_db_stop_batch();
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(BATCH_DEPTH.load(Ordering::SeqCst), 0);

    BATCH_DEPTH.store(0, Ordering::SeqCst);
    REFRESH_REQUESTED.store(false, Ordering::SeqCst);
}

#[test]
fn get_sub_folders_lists_directories() {
    let _guard = TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join("acacia_test_subfolders");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(dir.join("sub1"));
    let _ = std::fs::create_dir_all(dir.join("sub2"));
    std::fs::write(dir.join("file.txt"), "data").unwrap();

    set_project_assets_path(dir.clone());

    let path = "";
    let mut len: i32 = 0;
    let ptr =
        unsafe { acacia_asset_db_get_sub_folders(path.as_ptr(), path.len() as i32, &mut len) };
    assert!(len > 0);
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert!(json.contains("sub1"));
    assert!(json.contains("sub2"));
    assert!(!json.contains("file.txt"));

    let _ = std::fs::remove_dir_all(&dir);
    update_asset_database(vec![]);
}

#[test]
fn list_directory_lists_all_entries() {
    let _guard = TEST_LOCK.lock().unwrap();
    let dir = std::env::temp_dir().join("acacia_test_listdir");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(dir.join("subdir"));
    std::fs::write(dir.join("file.txt"), "data").unwrap();

    set_project_assets_path(dir.clone());

    let path = "";
    let mut len: i32 = 0;
    let ptr = unsafe { acacia_asset_db_list_directory(path.as_ptr(), path.len() as i32, &mut len) };
    assert!(len > 0);
    let json = unsafe { String::from_raw_parts(ptr, len as usize, len as usize) };
    assert!(json.contains("subdir"));
    assert!(json.contains("file.txt"));

    let _ = std::fs::remove_dir_all(&dir);
    update_asset_database(vec![]);
}

/// Source-shape guard: the split must stay split. The thin `asset_database`
/// entrypoint must declare the submodules and must not carry the moved
/// implementation bodies inline.
#[test]
fn asset_database_module_is_split() {
    let parent = include_str!("../asset_database.rs");
    assert!(parent.contains("mod state;"), "state submodule missing");
    assert!(parent.contains("mod fs_ops;"), "fs_ops submodule missing");
    assert!(parent.contains("mod query;"), "query submodule missing");
    assert!(parent.contains("mod labels;"), "labels submodule missing");
    assert!(parent.contains("mod path;"), "path submodule missing");
    assert!(
        !parent.contains("fn normalize_asset_db_path"),
        "path helper leaked back into the entrypoint"
    );
    assert!(
        !parent.contains("struct AssetDatabaseState"),
        "state model leaked back into the entrypoint"
    );
    assert!(
        !parent.contains("pub unsafe extern \"C\" fn acacia_asset_db_find"),
        "query FFI leaked back into the entrypoint"
    );
}
