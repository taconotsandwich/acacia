use super::*;

#[test]
fn host_routes_world_document_surface() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);

    let current = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.Current"));

    assert!(current.is_success());
    let document = current.value.unwrap();
    let document_id = string_field(&document, "id").to_string();
    assert_eq!(string_field(&document, "path"), document_id);
    assert_eq!(string_field(&document, "name"), "main");

    let path = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.Path")
            .with_argument("id", document_id.clone().into()),
    );
    assert_eq!(path.value.unwrap().as_str(), Some(document_id.as_str()));

    let name = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.Name")
            .with_argument("id", document_id.clone().into()),
    );
    assert_eq!(name.value.unwrap().as_str(), Some("main"));

    let dirty = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.IsDirty")
            .with_argument("id", document_id.clone().into()),
    );
    assert_eq!(dirty.value.unwrap().as_bool(), Some(false));

    let roots = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.Roots")
            .with_argument("id", document_id.clone().into()),
    );
    let EditorHostValue::List(root_ids) = roots.value.unwrap() else {
        panic!("expected root node id list");
    };
    assert!(!root_ids.is_empty());

    let opened = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.Open")
            .with_argument("path", document_id.clone().into()),
    );
    assert!(opened.is_success());
    let opened_document = opened.value.unwrap();
    assert_eq!(string_field(&opened_document, "id"), document_id);

    let new_document_path = "assets/worlds/new.acacia";
    let created = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.New")
            .with_argument("path", new_document_path.into()),
    );
    assert!(created.is_success());
    let created_document = created.value.unwrap();
    assert_eq!(string_field(&created_document, "id"), new_document_path);
    assert_eq!(string_field(&created_document, "name"), "new");

    let stale_save = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.Save").with_argument("id", document_id.into()),
    );
    let error = stale_save.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("is not the active world document"));

    let closed = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.Close")
            .with_argument("id", new_document_path.into()),
    );
    assert!(closed.is_success());

    let current_after_close = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.Current"));
    assert_eq!(current_after_close.value, Some(EditorHostValue::Null));

    let roots_after_close = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.Roots")
            .with_argument("id", new_document_path.into()),
    );
    assert_eq!(roots_after_close.error.unwrap().kind, EditorHostErrorKind::State);
}

#[test]
fn host_refresh_route_scan_only_then_import_stale() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/refresh.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();
    assert_eq!(
        session.import_asset("assets/custom/refresh.txt").status,
        EditorCommandStatus::Succeeded
    );
    let mut host = EditorFixture::with_session(session);

    std::fs::write(&asset_path, "updated").unwrap();
    let scan = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Assets.Refresh")
            .with_argument("options", object([("mode", "ScanOnly".to_string().into())])),
    );

    assert!(scan.is_success());
    let scan_value = scan.value.as_ref().expect("refresh returns counts");
    assert_eq!(i64_field(scan_value, "staleCount"), 1);
    assert_eq!(i64_field(scan_value, "importedCount"), 0);
    assert!(
        host.session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/refresh.txt" && asset.lifecycle_state.label() == "Import Stale")
    );

    let import = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Assets.Refresh")
            .with_argument("options", object([("mode", "ImportStale".to_string().into())])),
    );

    assert!(import.is_success());
    let import_value = import.value.as_ref().expect("refresh returns counts");
    assert_eq!(i64_field(import_value, "staleCount"), 1);
    assert_eq!(i64_field(import_value, "importedCount"), 1);
    assert!(
        host.session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/refresh.txt" && asset.lifecycle_state.label() == "Imported")
    );
}

#[test]
fn host_refresh_route_rejects_missing_or_unknown_mode() {
    let mut host = EditorFixture::new();

    let missing = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Assets.Refresh"));
    assert_eq!(
        missing.error.expect("missing options fails").kind,
        EditorHostErrorKind::InvalidArguments
    );

    let unknown = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Assets.Refresh")
            .with_argument("options", object([("mode", "AutoImport".to_string().into())])),
    );
    let error = unknown.error.expect("unknown mode fails");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("unknown asset refresh mode"));
}

#[test]
fn host_routes_asset_rename_delete_and_undo() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/player.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "player").unwrap();
    session.register_asset("assets/custom/player.txt");
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .id
        .clone();
    let mut host = EditorFixture::with_session(session);

    let renamed = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Assets.Rename")
            .with_argument("id", asset_id.clone().into())
            .with_argument("newName", "hero.txt".into()),
    );
    assert!(renamed.is_success());
    assert!(project_dir.join("assets/custom/hero.txt").exists());

    let undone = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Undo.Undo"));
    assert!(undone.is_success());
    assert!(project_dir.join("assets/custom/player.txt").exists());

    let deleted = host
        .dispatch(EditorHostRequest::new("Acacia.Editor.Session.Assets.Delete").with_argument("id", asset_id.into()));
    assert!(deleted.is_success());
    assert!(!project_dir.join("assets/custom/player.txt").exists());
}

#[test]
fn host_routes_asset_preview_reports_image_dimensions_and_thumbnail_pixels() {
    use base64::Engine as _;

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let texture_dir = project_dir.join("assets/textures");
    std::fs::create_dir_all(&texture_dir).unwrap();
    let mut small = image::RgbaImage::new(17, 9);
    for pixel in small.pixels_mut() {
        *pixel = image::Rgba([255, 128, 64, 255]);
    }
    small.save(texture_dir.join("hero.png")).unwrap();
    let large = image::RgbaImage::from_pixel(128, 64, image::Rgba([10, 20, 30, 255]));
    large.save(texture_dir.join("banner.png")).unwrap();
    std::fs::write(texture_dir.join("notes.txt"), "hello").unwrap();

    session.register_asset("assets/textures/hero.png");
    session.register_asset("assets/textures/banner.png");
    session.register_asset("assets/textures/notes.txt");
    let snapshot = session.snapshot();
    let id_for = |path: &str| {
        snapshot
            .assets
            .iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id
            .clone()
    };
    let hero_id = id_for("assets/textures/hero.png");
    let banner_id = id_for("assets/textures/banner.png");
    let notes_id = id_for("assets/textures/notes.txt");
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Assets.GetPreview").with_argument("id", hero_id.clone().into()),
    );
    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(string_field(&value, "asset"), hero_id);
    assert_eq!(u64_field(&value, "width"), 17);
    assert_eq!(u64_field(&value, "height"), 9);
    let image_value = object_field_value(&value, "image");
    assert_eq!(u64_field(image_value, "width"), 17);
    assert_eq!(u64_field(image_value, "height"), 9);
    let pixels = base64::engine::general_purpose::STANDARD
        .decode(string_field(image_value, "pixelsBase64"))
        .unwrap();
    assert_eq!(pixels.len(), 17 * 9 * 4);
    assert_eq!(&pixels[..4], &[255, 128, 64, 255]);

    // Source pixel size stays on the top-level preview; the thumbnail image is
    // clamped to the 64px thumbnail box.
    let banner = host
        .dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Assets.GetPreview")
                .with_argument("id", banner_id.clone().into()),
        )
        .value
        .unwrap();
    assert_eq!(u64_field(&banner, "width"), 128);
    assert_eq!(u64_field(&banner, "height"), 64);
    let banner_image = object_field_value(&banner, "image");
    assert_eq!(u64_field(banner_image, "width"), 64);
    assert_eq!(u64_field(banner_image, "height"), 32);
    let banner_pixels = base64::engine::general_purpose::STANDARD
        .decode(string_field(banner_image, "pixelsBase64"))
        .unwrap();
    assert_eq!(banner_pixels.len(), 64 * 32 * 4);

    // An asset without pixels or a preview thumbnail returns 0x0 and null image.
    let notes = host
        .dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Assets.GetPreview").with_argument("id", notes_id.into()),
        )
        .value
        .unwrap();
    assert_eq!(u64_field(&notes, "width"), 0);
    assert_eq!(u64_field(&notes, "height"), 0);
    assert_eq!(object_field_value(&notes, "image"), &EditorHostValue::Null);
}

#[test]
fn host_routes_asset_preview_fails_for_missing_image_source() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.register_asset("assets/textures/missing.png");
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/textures/missing.png")
        .unwrap()
        .id
        .clone();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Assets.GetPreview").with_argument("id", asset_id.into()),
    );

    let error = response.error.expect("missing source should be explicit");
    assert_eq!(error.kind, EditorHostErrorKind::Asset);
    assert!(error.message.contains("could not be read"));
}
