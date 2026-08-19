use super::*;

#[cfg(test)]
mod cases {
    use super::*;
    #[cfg(feature = "acacia-audio")]
    use acacia_audio::AudioClip;
    use acacia_ecs::World;
    #[cfg(feature = "acacia-rendering")]
    use acacia_image::Image;
    #[cfg(any(feature = "acacia-audio", feature = "acacia-rendering"))]
    use acacia_loader::handle::{Handle, UntypedHandle};
    use acacia_loader::{AssetServer, HandleState, TextAsset, TextAssetLoader, TomlCatalog};
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::StatusCode;
    #[cfg(feature = "acacia-audio")]
    use std::sync::Arc;
    use std::sync::{Mutex, MutexGuard};

    static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

    struct WorldPtrTestGuard {
        _lock: MutexGuard<'static, ()>,
    }

    impl WorldPtrTestGuard {
        fn new(world: &mut World) -> Self {
            let lock = WORLD_PTR_LOCK.lock().unwrap();
            assert!(set_world_ptr(world as *mut World));
            Self { _lock: lock }
        }
    }

    impl Drop for WorldPtrTestGuard {
        fn drop(&mut self) {
            assert!(clear_world_ptr());
        }
    }

    #[test]
    fn material_request_matches_concrete_material_catalog_types_only() {
        assert!(catalog_type_matches_request(
            "acacia.material.unlit",
            "Material"
        ));
        assert!(catalog_type_matches_request(
            "acacia.material.pbr",
            "Material"
        ));
        assert!(catalog_type_matches_request(
            "acacia.material.stylized",
            "Material"
        ));
        // Runtime type names are not catalog type names: no producer writes
        // one into a catalog, so a request must not match them.
        assert!(!catalog_type_matches_request("UnlitMaterial", "Material"));
        assert!(!catalog_type_matches_request("LitMaterial", "Material"));
        assert!(!catalog_type_matches_request("PbrMaterial", "Material"));
        assert!(!catalog_type_matches_request(
            "StylizedMaterial",
            "Material"
        ));
        assert!(!catalog_type_matches_request("Material", "Material"));
        assert!(!catalog_type_matches_request("Texture", "Material"));
    }

    #[cfg(feature = "acacia-audio")]
    fn make_loaded_audio_clip_handle(clip: AudioClip) -> u64 {
        let handle = Handle::<AudioClip>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(clip));
        alloc_asset_handle(UntypedHandle::from_typed(&handle))
    }

    #[cfg(feature = "acacia-rendering")]
    fn make_loaded_image_handle(image: Image) -> u64 {
        let handle = Handle::<Image>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(image));
        alloc_asset_handle(UntypedHandle::from_typed(&handle))
    }

    #[test]
    fn asset_load_null_key_returns_invalid() {
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load(std::ptr::null(), 0, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[cfg(feature = "acacia-rendering")]
    #[test]
    fn texture_asset_metadata_reports_format_and_mips() {
        let handle = make_loaded_image_handle(Image {
            width: 4,
            height: 4,
            format: acacia_image::ImageFormat::Bc7,
            data: vec![0; 16],
            mips: vec![acacia_image::ImageMip {
                width: 2,
                height: 2,
                data: vec![0; 16],
            }],
        });

        assert_eq!(acacia_texture_asset_width(handle), 4);
        assert_eq!(acacia_texture_asset_height(handle), 4);
        assert_eq!(acacia_texture_asset_format(handle), 1);
        assert_eq!(acacia_texture_asset_mip_count(handle), 2);
        assert_eq!(release_asset_handle(handle), StatusCode::Ok);
    }

    #[test]
    fn asset_load_null_out_returns_invalid() {
        let key = "test";
        let status =
            unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_negative_len_returns_invalid() {
        let key = "test";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load(key.as_ptr(), -1, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_blank_key_returns_invalid() {
        let key = " ";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_no_world_returns_error() {
        let key = "textures/hero.png";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[cfg(feature = "acacia-audio")]
    #[test]
    fn audio_clip_load_type_reports_buffer() {
        let handle = make_loaded_audio_clip_handle(AudioClip::buffered(
            Arc::from([0.0f32, 0.0].as_slice()),
            48_000,
            1,
            2,
            2.0 / 48_000.0,
        ));

        assert_eq!(acacia_audio_clip_load_type(handle), 0);
    }

    #[cfg(feature = "acacia-audio")]
    #[test]
    fn audio_clip_load_type_reports_streaming() {
        let handle = make_loaded_audio_clip_handle(AudioClip::streaming(
            std::path::PathBuf::from("music.ogg"),
            acacia_audio::AudioCodec::Vorbis,
            48_000,
            2,
            96_000,
            2.0,
        ));

        assert_eq!(acacia_audio_clip_load_type(handle), 1);
    }

    #[test]
    fn asset_load_ref_null_id_returns_invalid() {
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_ref(std::ptr::null(), &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_ref_null_out_returns_invalid() {
        let bytes = [0u8; 16];
        let status = unsafe { acacia_asset_load_ref(bytes.as_ptr(), std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_ref_empty_id_returns_invalid() {
        let bytes = [0u8; 16];
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_ref(bytes.as_ptr(), &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_ref_no_world_returns_error() {
        let id = AssetId::new();
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_ref(id.uuid().as_bytes().as_ptr(), &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn asset_type_name_ref_null_id_returns_negative() {
        let mut buffer = [0u8; 16];
        let len = unsafe {
            acacia_asset_type_name_ref(std::ptr::null(), buffer.as_mut_ptr(), buffer.len() as i32)
        };
        assert_eq!(len, i32::MIN);
    }

    #[test]
    fn asset_type_name_ref_no_world_returns_negative() {
        let bytes = [0u8; 16];
        let mut buffer = [0u8; 16];
        let len = unsafe {
            acacia_asset_type_name_ref(bytes.as_ptr(), buffer.as_mut_ptr(), buffer.len() as i32)
        };
        assert_eq!(len, i32::MIN);
    }

    #[test]
    fn asset_type_compatible_rejects_blank_requested_type() {
        let id = AssetId::new();
        let type_name = " ";
        let result = unsafe {
            acacia_asset_type_compatible_ref(
                id.uuid().as_bytes().as_ptr(),
                type_name.as_ptr(),
                type_name.len() as i32,
            )
        };
        assert_eq!(result, -1);
    }

    #[test]
    fn asset_catalog_inspection_returns_path_dependencies_and_dependents() {
        let id = AssetId::new();
        let dependency_id = AssetId::new();
        let toml_str = format!(
            r#"
schema = 1

[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
dependencies = ["{dependency_id}"]
keys = ["project://assets/texts/story.txt"]

[[entries]]
asset_id = "{dependency_id}"
type_name = "TextAsset"
content_group = 1
offset = 3
compressed_size = 3
uncompressed_size = 3
keys = ["project://assets/texts/dependency.txt"]
"#
        );

        let mut world = World::new();
        let mut server = AssetServer::new();
        server.add_catalog(TomlCatalog::from_toml(&toml_str).unwrap());
        world.insert_resource(server);
        let _guard = WorldPtrTestGuard::new(&mut world);

        let mut path = [0u8; 64];
        let path_len = unsafe {
            acacia_asset_path_ref(
                id.uuid().as_bytes().as_ptr(),
                path.as_mut_ptr(),
                path.len() as i32,
            )
        };
        assert_eq!(path_len, "project://assets/texts/story.txt".len() as i32);
        assert_eq!(
            std::str::from_utf8(&path[..path_len as usize]).unwrap(),
            "project://assets/texts/story.txt"
        );

        assert_eq!(
            unsafe { acacia_asset_dependency_count_ref(id.uuid().as_bytes().as_ptr()) },
            1
        );
        let mut dependency_bytes = [0u8; 16];
        let status = unsafe {
            acacia_asset_dependency_ref(
                id.uuid().as_bytes().as_ptr(),
                0,
                dependency_bytes.as_mut_ptr(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(dependency_bytes, *dependency_id.uuid().as_bytes());

        assert_eq!(
            unsafe { acacia_asset_dependent_count_ref(dependency_id.uuid().as_bytes().as_ptr()) },
            1
        );
        let mut dependent_bytes = [0u8; 16];
        let status = unsafe {
            acacia_asset_dependent_ref(
                dependency_id.uuid().as_bytes().as_ptr(),
                0,
                dependent_bytes.as_mut_ptr(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(dependent_bytes, *id.uuid().as_bytes());
    }

    #[test]
    fn asset_reload_ref_updates_loaded_asset() {
        let id = AssetId::new();
        let mut world = World::new();
        let mut server = AssetServer::new();
        server.register_loader(TextAssetLoader);
        let handle = server.load_from_bytes::<TextAsset>(id, b"before");
        assert_eq!(handle.state(), HandleState::Loaded);
        world.insert_resource(server);
        let _guard = WorldPtrTestGuard::new(&mut world);

        let bytes = b"after";
        let status = unsafe {
            acacia_asset_reload_ref(
                id.uuid().as_bytes().as_ptr(),
                bytes.as_ptr(),
                bytes.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let server = world.resource::<AssetServer>();
        let handle = server
            .get_handle::<TextAsset>(id)
            .expect("text handle should still exist");
        assert_eq!(handle.get().unwrap().text, "after");
    }

    /// Call the resident-count FFI for a catalog type name (lives outside any
    /// world borrow so the body can mutate the server between counts).
    fn resident_count(type_name: &str) -> i32 {
        unsafe { acacia_asset_resident_count(type_name.as_ptr(), type_name.len() as i32) }
    }

    #[test]
    fn asset_resident_count_rises_on_load_and_falls_on_release() {
        let mut world = World::new();
        let mut server = AssetServer::new();
        server.register_loader(TextAssetLoader);

        // Three resident TextAssets, created as anonymous (no catalog) assets the
        // same way Mesh.Create mints script meshes: load_from_bytes records the
        // type even without a catalog entry.
        let ids: Vec<AssetId> = (0..3).map(|_| AssetId::new()).collect();
        for id in &ids {
            let handle = server.load_from_bytes::<TextAsset>(*id, b"x");
            assert_eq!(handle.state(), HandleState::Loaded);
        }
        world.insert_resource(server);
        let _guard = WorldPtrTestGuard::new(&mut world);

        // Count rose by exactly the number created.
        assert_eq!(resident_count("TextAsset"), 3);

        // Releasing one drops the resident count by one (load_records is kept in
        // lockstep with the live handle map).
        {
            let server = world.resource::<AssetServer>();
            assert!(server.release(ids[0]));
        }
        assert_eq!(resident_count("TextAsset"), 2);

        // A type with no resident assets reports zero, not an error.
        assert_eq!(resident_count("Mesh"), 0);
    }

    #[test]
    fn asset_resident_count_no_world_returns_error() {
        // No world pointer installed -> -1 (the documented failure sentinel).
        assert_eq!(resident_count("TextAsset"), -1);
    }

    #[test]
    fn asset_resident_count_rejects_null_and_empty() {
        let mut world = World::new();
        let server = AssetServer::new();
        world.insert_resource(server);
        let _guard = WorldPtrTestGuard::new(&mut world);

        assert_eq!(
            unsafe { acacia_asset_resident_count(std::ptr::null(), 0) },
            -1
        );
        assert_eq!(resident_count("   "), -1);
    }

    #[test]
    fn asset_load_label_null_returns_invalid() {
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_label(std::ptr::null(), 0, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_label_null_out_returns_invalid() {
        let label = "level_1";
        let status = unsafe {
            acacia_asset_load_label(label.as_ptr(), label.len() as i32, std::ptr::null_mut())
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_label_negative_len_returns_invalid() {
        let label = "level_1";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_label(label.as_ptr(), -1, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_label_blank_returns_invalid() {
        let label = " ";
        let mut out: u64 = 0;
        let status =
            unsafe { acacia_asset_load_label(label.as_ptr(), label.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_label_no_world_returns_error() {
        let label = "level_1";
        let mut out: u64 = 0;
        let status =
            unsafe { acacia_asset_load_label(label.as_ptr(), label.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn handle_state_invalid_returns_invalid_sentinel() {
        let state = acacia_handle_state(99999);
        assert_eq!(state, u8::MAX);
    }

    #[test]
    fn handle_progress_invalid_returns_negative() {
        let progress = acacia_handle_progress(99999);
        assert_eq!(progress, -1.0);
    }

    #[test]
    fn handle_error_invalid_returns_negative() {
        let mut buffer = [0u8; 16];
        let len = unsafe { acacia_handle_error(99999, buffer.as_mut_ptr(), buffer.len() as i32) };
        assert_eq!(len, -1);
    }

    #[test]
    fn handle_error_negative_len_returns_negative() {
        let mut buffer = [0u8; 16];
        let len = unsafe { acacia_handle_error(99999, buffer.as_mut_ptr(), -1) };
        assert_eq!(len, -1);
    }

    #[test]
    fn binary_asset_bytes_negative_len_returns_negative() {
        let mut buffer = [0u8; 16];
        let len = unsafe { acacia_binary_asset_bytes(99999, buffer.as_mut_ptr(), -1) };
        assert_eq!(len, -1);
    }

    #[cfg(feature = "acacia-rendering3d")]
    #[test]
    fn material_asset_scalars_invalid_handle_return_negative() {
        assert_eq!(acacia_material_asset_metallic(99999), -1.0);
        assert_eq!(acacia_material_asset_roughness(99999), -1.0);
    }

    #[test]
    fn handle_release_invalid_returns_error() {
        let status = acacia_handle_release(99999);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn handle_add_ref_invalid_returns_error() {
        let status = acacia_handle_add_ref(99999);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn group_is_complete_invalid_returns_negative() {
        let complete = acacia_group_is_complete(99999);
        assert_eq!(complete, -1);
    }

    #[test]
    fn group_has_failed_invalid_returns_negative() {
        let failed = acacia_group_has_failed(99999);
        assert_eq!(failed, -1);
    }

    #[test]
    fn group_counts_invalid_return_negative() {
        assert_eq!(acacia_group_total_count(99999), -1);
        assert_eq!(acacia_group_loaded_count(99999), -1);
        assert_eq!(acacia_group_failed_count(99999), -1);
        assert_eq!(acacia_group_error_count(99999), -1);
    }

    #[test]
    fn group_error_invalid_returns_error() {
        let mut bytes = [0u8; 16];
        let status = unsafe { acacia_group_error_id(99999, 0, bytes.as_mut_ptr()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let len =
            unsafe { acacia_group_error_message(99999, 0, bytes.as_mut_ptr(), bytes.len() as i32) };
        assert_eq!(len, -1);

        let len = unsafe { acacia_group_error_message(99999, 0, bytes.as_mut_ptr(), -1) };
        assert_eq!(len, -1);
    }

    #[test]
    fn group_dispose_invalid_returns_error() {
        let status = acacia_group_dispose(99999);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn preload_null_label_returns_invalid() {
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_preload(std::ptr::null(), 0, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn preload_null_out_returns_invalid() {
        let label = "level_1";
        let status = unsafe {
            acacia_asset_preload(label.as_ptr(), label.len() as i32, std::ptr::null_mut())
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn preload_negative_len_returns_invalid() {
        let label = "level_1";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_preload(label.as_ptr(), -1, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn preload_blank_label_returns_invalid() {
        let label = " ";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_preload(label.as_ptr(), label.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn preload_no_world_returns_error() {
        let label = "level_1";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_preload(label.as_ptr(), label.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn load_group_null_out_returns_invalid() {
        let status = unsafe { acacia_asset_load_group(1, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn load_group_no_world_returns_error() {
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_group(1, &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn add_catalog_null_data_returns_invalid() {
        let status = unsafe { acacia_asset_add_catalog(std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn add_catalog_negative_len_returns_invalid() {
        let data = [0u8; 4];
        let status = unsafe { acacia_asset_add_catalog(data.as_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn add_catalog_empty_data_returns_invalid() {
        let data = [0u8; 1];
        let status = unsafe { acacia_asset_add_catalog(data.as_ptr(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn unload_label_null_returns_negative() {
        let count = unsafe { acacia_asset_unload_label(std::ptr::null(), 0) };
        assert_eq!(count, -1);
    }

    #[test]
    fn unload_label_negative_len_returns_negative() {
        let label = "level_1";
        let count = unsafe { acacia_asset_unload_label(label.as_ptr(), -1) };
        assert_eq!(count, -1);
    }

    #[test]
    fn unload_label_blank_returns_negative() {
        let label = " ";
        let count = unsafe { acacia_asset_unload_label(label.as_ptr(), label.len() as i32) };
        assert_eq!(count, -1);
    }

    #[test]
    fn unload_label_no_world_returns_negative() {
        let label = "level_1";
        let count = unsafe { acacia_asset_unload_label(label.as_ptr(), label.len() as i32) };
        assert_eq!(count, -1);
    }
}
