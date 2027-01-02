use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UIAuthoringEntryKind, UIAuthoringFragment, UIAuthoringObligation};
use acacia_ui_compiler::{assemble_authoring_manifest, compile_ui_document};
use acacia_ui_core::UINodeDocument;

#[test]
fn package_gallery_checks_compile_ownership_and_schema_without_claiming_behavior() {
    let package = |schema| {
        UIAuthoringFragment::new(DescriptorKey::new("acacia-video").unwrap(), schema)
            .with_runtime_extension(DescriptorKey::new("acacia-video.ui").unwrap())
            .package_entry(UIAuthoringEntryKind::Element, "video", "package_video")
            .unwrap()
    };
    let markup = "<!DOCTYPE html><html><body><video id=\"screen\"></video></body></html>";
    let core = assemble_authoring_manifest(&[]).unwrap();
    assert!(compile_ui_document("gallery.html", markup, &core).is_err());
    let manifest = assemble_authoring_manifest(&[package(3)]).unwrap();
    let entry = manifest.entry(UIAuthoringEntryKind::Element, "video").unwrap();
    assert!(
        matches!(entry.obligation(), UIAuthoringObligation::Package { owner, .. } if owner.as_str() == "acacia-video")
    );
    let compiled = compile_ui_document("gallery.html", markup, &manifest).unwrap();
    let bytes = acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&compiled)).unwrap();
    let (_asset, loaded) = UINodeDocument::from_node_bytes(&bytes).unwrap();
    assert_eq!(loaded.manifest_digest, manifest.digest());
    let requirement = loaded
        .packages
        .iter()
        .find(|package| package.owner == "acacia-video")
        .unwrap();
    assert_eq!(requirement.schema_version, 3);
    assert_eq!(requirement.runtime_extension.as_deref(), Some("acacia-video.ui"));
    assert_eq!(loaded.package_elements[0].entry, entry.id());
    let newer = assemble_authoring_manifest(&[package(4)]).unwrap();
    assert_ne!(newer.digest(), loaded.manifest_digest);
    assert!(assemble_authoring_manifest(&[package(3), package(4)]).is_err());
}
