use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UIAuthoringEntryKind, UIAuthoringFragment};
use acacia_ui_core::CompiledUIDocument;

use crate::packages::{UIPackageDescriptor, UIPackageRefusal, UIPackageRegistry};

fn fragment(owner: &str, schema_version: u32, extension: Option<&str>) -> UIAuthoringFragment {
    let mut fragment = UIAuthoringFragment::new(
        DescriptorKey::new(owner).expect("owner is a descriptor key"),
        schema_version,
    );
    if let Some(extension) = extension {
        fragment =
            fragment.with_runtime_extension(DescriptorKey::new(extension).expect("extension is a descriptor key"));
    }
    fragment
        .package_entry(UIAuthoringEntryKind::Element, "video", "video_ui")
        .expect("video is a descriptor name")
}

fn required(owner: &str, schema_version: u32, extension: Option<&str>) -> CompiledUIDocument {
    required_by_compiled_document(&fragment(owner, schema_version, extension))
}

#[test]
fn a_descriptor_is_the_fragment_a_package_publishes() {
    let descriptor = UIPackageDescriptor::from_fragment(&fragment("acacia-video", 1, Some("acacia-video.ui")));
    assert_eq!(descriptor.owner, "acacia-video");
    assert_eq!(descriptor.schema_version, 1);
    assert_eq!(descriptor.runtime_extension.as_deref(), Some("acacia-video.ui"));
}

#[test]
fn registering_the_same_owner_twice_replaces_its_descriptor() {
    let mut registry = UIPackageRegistry::new();
    registry.register(UIPackageDescriptor::from_fragment(&fragment("acacia-video", 1, None)));
    registry.register(UIPackageDescriptor::from_fragment(&fragment(
        "acacia-video",
        2,
        Some("acacia-video.ui"),
    )));
    assert_eq!(registry.packages().len(), 1);
    let registered = registry.get("acacia-video").expect("the package is known");
    assert_eq!(registered.schema_version, 2);
    assert_eq!(registered.runtime_extension.as_deref(), Some("acacia-video.ui"));
}

#[test]
fn a_runtime_with_the_package_accepts_the_document() {
    let mut registry = UIPackageRegistry::new();
    registry.register(UIPackageDescriptor::from_fragment(&fragment(
        "acacia-video",
        1,
        Some("acacia-video.ui"),
    )));
    assert_eq!(
        registry.refusal(&required("acacia-video", 1, Some("acacia-video.ui"))),
        None
    );
    assert_eq!(registry.refusal(&crate::test_support::document("<body></body>")), None);
}

#[test]
fn a_runtime_without_the_package_refuses_the_document() {
    let registry = UIPackageRegistry::new();
    let refusal = registry
        .refusal(&required("acacia-video", 1, Some("acacia-video.ui")))
        .expect("an unregistered package is refused");
    assert_eq!(
        refusal,
        UIPackageRefusal::MissingPackage {
            owner: "acacia-video".to_owned(),
        }
    );
    assert!(refusal.to_string().contains("has no `acacia-video` package registered"));
}

#[test]
fn a_different_schema_version_is_refused() {
    let mut registry = UIPackageRegistry::new();
    registry.register(UIPackageDescriptor::from_fragment(&fragment(
        "acacia-video",
        2,
        Some("acacia-video.ui"),
    )));
    let refusal = registry
        .refusal(&required("acacia-video", 1, Some("acacia-video.ui")))
        .expect("a document from another schema version is refused");
    assert_eq!(
        refusal,
        UIPackageRefusal::SchemaVersion {
            owner: "acacia-video".to_owned(),
            document: 1,
            runtime: 2,
        }
    );
    assert!(refusal.to_string().contains("version 1"));
    assert!(refusal.to_string().contains("version 2"));
}

#[test]
fn a_package_without_the_documents_extension_is_refused() {
    let mut registry = UIPackageRegistry::new();
    registry.register(UIPackageDescriptor::from_fragment(&fragment("acacia-video", 1, None)));
    let refusal = registry
        .refusal(&required("acacia-video", 1, Some("acacia-video.ui")))
        .expect("a package that provides no extension is refused");
    assert_eq!(
        refusal,
        UIPackageRefusal::MissingExtension {
            owner: "acacia-video".to_owned(),
            extension: "acacia-video.ui".to_owned(),
        }
    );
}

/// A document authored the way a project authors one: markup compiled against
/// the manifest its build assembled, projected into the document a canvas
/// mounts. What it needs is what the compiler wrote into it, not a list a test
/// made up.
fn required_by_compiled_document(manifest_fragment: &UIAuthoringFragment) -> CompiledUIDocument {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(std::slice::from_ref(manifest_fragment))
        .expect("one package merges with the engine");
    acacia_ui_compiler::compile_ui_document(
        "tests/document.html",
        "<!DOCTYPE html><html><body><video acacia-id=\"clip\"></video></body></html>",
        &manifest,
    )
    .expect("the document compiles")
}

#[test]
fn the_requirement_a_document_carries_is_the_descriptor_its_package_publishes() {
    let published = fragment("acacia-video", 1, Some("acacia-video.ui"));
    let required = required_by_compiled_document(&published);
    let package = &required.packages()[0];
    assert_eq!(required.string(package.owner), "acacia-video");
    assert_eq!(package.schema_version, 1);
    assert_eq!(
        package.runtime_extension.map(|id| required.string(id)),
        Some("acacia-video.ui")
    );

    let mut registry = UIPackageRegistry::new();
    registry.register(UIPackageDescriptor::from_fragment(&published));
    assert_eq!(
        registry.refusal(&required),
        None,
        "a runtime holding the package the document was compiled against mounts it"
    );

    // The same package one authoring version on is a different surface. A
    // compiled document is build output: it is rebuilt against the runtime's
    // packages rather than mounted against the ones it was not compiled for.
    let mut moved_on = UIPackageRegistry::new();
    moved_on.register(UIPackageDescriptor::from_fragment(&fragment(
        "acacia-video",
        2,
        Some("acacia-video.ui"),
    )));
    assert_eq!(
        moved_on.refusal(&required),
        Some(UIPackageRefusal::SchemaVersion {
            owner: "acacia-video".to_owned(),
            document: 1,
            runtime: 2,
        })
    );
    assert_eq!(
        UIPackageRegistry::new().refusal(&required),
        Some(UIPackageRefusal::MissingPackage {
            owner: "acacia-video".to_owned(),
        })
    );
}
