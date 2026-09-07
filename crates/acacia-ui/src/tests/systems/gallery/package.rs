use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringFragment, UiAuthoringObligation};
use acacia_ui_compiler::{assemble_authoring_manifest, compile_ui_document};
use acacia_ui_core::compiled::CompiledUiDocument;

#[test]
fn package_gallery_checks_compile_ownership_and_schema_without_claiming_behavior() {
    let package = |schema| {
        UiAuthoringFragment::new(DescriptorKey::new("acacia-video").unwrap(), schema)
            .with_runtime_extension(DescriptorKey::new("acacia-video.ui").unwrap())
            .package_entry(UiAuthoringEntryKind::Element, "video", "package_video")
            .unwrap()
    };
    let markup = "<html><body><video id=\"screen\"></video></body></html>";
    let core = assemble_authoring_manifest(&[]).unwrap();
    assert!(compile_ui_document("gallery.html", markup, &core).is_err());
    let manifest = assemble_authoring_manifest(&[package(3)]).unwrap();
    let entry = manifest
        .entry(UiAuthoringEntryKind::Element, "video")
        .unwrap();
    assert!(
        matches!(entry.obligation(), UiAuthoringObligation::Package { owner, .. } if owner.as_str() == "acacia-video")
    );
    let compiled = compile_ui_document("gallery.html", markup, &manifest).unwrap();
    let loaded = CompiledUiDocument::from_bytes(&compiled.to_bytes()).unwrap();
    assert_eq!(loaded.manifest_digest(), manifest.digest());
    let requirement = loaded
        .packages()
        .iter()
        .find(|package| loaded.string(package.owner) == "acacia-video")
        .unwrap();
    assert_eq!(requirement.schema_version, 3);
    assert_eq!(
        loaded.string(requirement.runtime_extension.unwrap()),
        "acacia-video.ui"
    );
    assert_eq!(loaded.package_elements()[0].entry, entry.id());
    let newer = assemble_authoring_manifest(&[package(4)]).unwrap();
    assert_ne!(newer.digest(), loaded.manifest_digest());
    assert!(assemble_authoring_manifest(&[package(3), package(4)]).is_err());
}
