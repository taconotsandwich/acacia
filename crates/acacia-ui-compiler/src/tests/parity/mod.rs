//! One document, two readers: what the editor previews and what the package
//! ships.
//!
//! The editor and the import are not two compilers. The editor parses a
//! document once, describes it for the author, and compiles that same tree to
//! accept an edit; the import compiles the file it read and writes the bytes a
//! runtime mounts. Both run this crate against the manifest the build
//! assembled, so what the editor shows is what the package ships: the same
//! identities, the same expansion, the same packages and bindings, the same
//! diagnostics, and the same bytes.

use acacia_api_desc::DescriptorKey;
use acacia_core::Asset;
use acacia_ui_api::{UIAuthoringEntryKind, UIAuthoringFragment, UIAuthoringManifest, UIBindingId, UIPropertyId};
use acacia_ui_core::compiled::{
    COMPILED_UI_DOCUMENT_SCHEMA_VERSION, CompiledBindingKind, CompiledUIDocument, CompiledUIDocumentError,
};

use crate::compile::{compile_ui_document, compile_ui_source};
use crate::descriptor::describe_ui_document;
use crate::diagnostic::UICompileErrorKind;
use crate::manifest::assemble_authoring_manifest;

/// A package that owns one element, standing in for any engine package a
/// project selects.
const PACKAGE_OWNER: &str = "acacia-test-package";
const PACKAGE_EXTENSION: &str = "acacia-test-package.ui";
const PACKAGE_SCHEMA_VERSION: u32 = u32::MAX;

/// What the import calls a document: the file it read.
const DOCUMENT_PATH: &str = "assets/ui/panel.html";

/// A document holding everything a preview and a package have to agree on: a
/// component with a parameter, a named slot and a default one, identities
/// scoped to the expansion that copied them, a writable text slot, a text and
/// a scalar binding, and an element an engine package owns.
const DOCUMENT: &str = r#"<!DOCTYPE html><html>
  <body>
    <acacia-component name="x-row">
      <acacia-param name="label" default="idle"></acacia-param>
      <div acacia-id="row">
        <label acacia-id="caption" acacia-bind-text="status">$label</label>
        <slot name="trailing"></slot>
        <slot></slot>
      </div>
    </acacia-component>
    <x-row label="ready">
      <input name="hp" acacia-bind-value="health">
      <gizmo slot="trailing" acacia-id="widget"></gizmo>
    </x-row>
  </body>
</html>
"#;

/// A document with two mistakes on two lines: an element no package declares,
/// and a binding on an element whose content it cannot write.
const BROKEN: &str = r#"<!DOCTYPE html><html>
  <body>
    <sprocket></sprocket>
    <p acacia-bind-text="score">split <span>text</span></p>
  </body>
</html>
"#;

fn manifest_with_package() -> UIAuthoringManifest {
    let owner = DescriptorKey::new(PACKAGE_OWNER).expect("the package key is valid");
    let extension = DescriptorKey::new(PACKAGE_EXTENSION).expect("the extension key is valid");
    let fragment = UIAuthoringFragment::new(owner, PACKAGE_SCHEMA_VERSION)
        .with_runtime_extension(extension)
        .package_entry(UIAuthoringEntryKind::Element, "gizmo", "test_package_ui")
        .expect("gizmo is a descriptor name");
    assemble_authoring_manifest(&[fragment]).expect("one package merges with the engine")
}

/// The document an import compiles [`DOCUMENT`] into.
fn compiled(manifest: &UIAuthoringManifest) -> CompiledUIDocument {
    compile_ui_document(DOCUMENT_PATH, DOCUMENT, manifest).expect("the document compiles")
}

/// The document a runtime mounts, read back from the bytes an import wrote.
fn mount(document: &CompiledUIDocument) -> CompiledUIDocument {
    CompiledUIDocument::from_bytes(&document.to_bytes()).expect("the bytes an import wrote are a document")
}

#[test]
fn the_preview_and_the_package_name_the_same_elements() {
    let manifest = manifest_with_package();
    let description = describe_ui_document(DOCUMENT_PATH, DOCUMENT, &manifest);
    let shipped = compiled(&manifest);

    assert!(
        description.compiles(),
        "the preview says the document imports: {:?}",
        description.diagnostics()
    );

    let previewed: Vec<&str> = description
        .elements()
        .iter()
        .filter_map(|element| element.identity.as_deref())
        .collect();
    let addressed: Vec<&str> = shipped
        .local_ids()
        .iter()
        .map(|local_id| shipped.string(local_id.name))
        .collect();
    assert_eq!(previewed, ["row", "caption", "widget"]);
    assert_eq!(
        addressed, previewed,
        "every identity the preview shows addresses an element the package ships"
    );

    let [row] = description.components() else {
        panic!("the document declares one component");
    };
    assert_eq!(row.name, "x-row");
    let params: Vec<(&str, Option<&str>)> = row
        .params
        .iter()
        .map(|param| (param.name.as_str(), param.default.as_deref()))
        .collect();
    assert_eq!(params, [("label", Some("idle"))]);
    let slots: Vec<Option<&str>> = row.slots.iter().map(|slot| slot.name.as_deref()).collect();
    assert_eq!(slots, [Some("trailing"), None]);

    let [instance] = shipped.instances() else {
        panic!("the one use site expands once");
    };
    assert_eq!(shipped.string(instance.component), row.name);
    assert_eq!(instance.parent, None, "the use site stands at document scope");

    // An identity written in a component body belongs to the expansion that
    // copied it, and content a use site projects into that expansion is scoped
    // to the same one. None of the three is addressable at document scope: the
    // instance is half of every address here.
    let [scope] = shipped.instance_path(shipped.local_ids()[0].element)[..] else {
        panic!("the expanded body stands in one instance");
    };
    for name in previewed {
        assert_eq!(
            shipped.element_by_local_id(name),
            None,
            "'{name}' answers to the expansion holding it, not to the document"
        );
    }
    let caption = shipped
        .element_by_local_id_in(Some(scope), "caption")
        .expect("the body's label was expanded");
    let widget = shipped
        .element_by_local_id_in(Some(scope), "widget")
        .expect("the fill was projected into the expansion");
    let element = shipped.element(widget).expect("the element resolves");
    assert_eq!(shipped.string(element.tag), "gizmo");

    let slot = shipped
        .text_slot(caption)
        .expect("the label's authored text is writable");
    assert_eq!(
        slot.text.and_then(|text| shipped.text(text)),
        Some("ready"),
        "the argument the use site passed is the text the runtime mounts"
    );
}

#[test]
fn the_preview_and_the_package_agree_on_packages_and_bindings() {
    let manifest = manifest_with_package();
    let description = describe_ui_document(DOCUMENT_PATH, DOCUMENT, &manifest);
    let shipped = compiled(&manifest);
    let mounted = mount(&shipped);

    let [previewed] = description.packages() else {
        panic!("the document needs one package");
    };
    assert_eq!(previewed.owner, PACKAGE_OWNER);
    assert_eq!(previewed.schema_version, PACKAGE_SCHEMA_VERSION);
    assert_eq!(previewed.runtime_extension.as_deref(), Some(PACKAGE_EXTENSION));

    let [requirement] = shipped.packages() else {
        panic!("the compiled document requires one package");
    };
    assert_eq!(shipped.string(requirement.owner), previewed.owner);
    assert_eq!(requirement.schema_version, previewed.schema_version);
    assert_eq!(
        requirement.runtime_extension.map(|id| shipped.string(id)),
        previewed.runtime_extension.as_deref()
    );
    assert_eq!(mounted.packages(), shipped.packages());

    // Both sides name the same manifest entry for the element the package
    // owns, so the preview's answer to what an element is comes from the
    // inventory the compiled document was written against.
    let [authored] = previewed.elements[..] else {
        panic!("one authored element comes from the package");
    };
    let gizmo = description
        .element(authored)
        .expect("the package's element is described");
    assert_eq!(gizmo.tag, "gizmo");
    assert_eq!(gizmo.owner.as_deref(), Some(PACKAGE_OWNER));
    let [package_element] = shipped.package_elements() else {
        panic!("one compiled element comes from the package");
    };
    assert_eq!(Some(package_element.entry), gizmo.declared);
    let [scope] = shipped.instance_path(package_element.element)[..] else {
        panic!("the package's element stands in the expansion that projected it");
    };
    assert_eq!(
        Some(package_element.element),
        shipped.element_by_local_id_in(Some(scope), "widget"),
        "the element the package owns is the element the preview named"
    );
    assert_eq!(package_element.package, 0, "it needs the one package");

    let previewed_bindings: Vec<(&str, crate::UIBindingTargetDescription)> = description
        .bindings()
        .iter()
        .map(|binding| (binding.name.as_str(), binding.target.clone()))
        .collect();
    assert_eq!(
        previewed_bindings,
        [
            (
                "status",
                crate::UIBindingTargetDescription::Property(UIPropertyId::TEXT)
            ),
            (
                "health",
                crate::UIBindingTargetDescription::Property(UIPropertyId::VALUE)
            ),
        ]
    );

    // A slot is one authored name, one identity, one kind. The preview reads
    // them off the manifest and the compiled document carries them; a mount
    // declares what it was compiled with and derives nothing again.
    let previewed_slots: Vec<(&str, UIBindingId, CompiledBindingKind)> = description
        .bindings()
        .iter()
        .map(|binding| {
            (
                binding.name.as_str(),
                binding.id,
                binding.kind.expect("the element offers the target"),
            )
        })
        .collect();
    let shipped_slots: Vec<(&str, UIBindingId, CompiledBindingKind)> = shipped
        .binding_slots()
        .iter()
        .map(|slot| (shipped.string(slot.name), slot.id, slot.kind))
        .collect();
    let mounted_slots: Vec<(&str, UIBindingId, CompiledBindingKind)> = mounted
        .binding_slots()
        .iter()
        .map(|slot| (mounted.string(slot.name), slot.id, slot.kind))
        .collect();
    assert_eq!(previewed_slots[0].2, CompiledBindingKind::Text);
    assert_eq!(previewed_slots, shipped_slots);
    assert_eq!(mounted_slots, shipped_slots);

    let driven: Vec<acacia_ui_core::CompiledBindingTarget> =
        mounted.bindings().iter().map(|binding| binding.target).collect();
    assert_eq!(
        driven,
        [
            acacia_ui_core::CompiledBindingTarget::Property(UIPropertyId::TEXT),
            acacia_ui_core::CompiledBindingTarget::Property(UIPropertyId::VALUE),
        ],
        "the elements the preview said the slots drive are the elements the mount drives"
    );
}

#[test]
fn the_editor_and_the_import_write_the_same_bytes() {
    let manifest = manifest_with_package();
    // The editor's path: parse once, describe that tree for the author, and
    // compile the same tree to accept the edit.
    let description = describe_ui_document(DOCUMENT_PATH, DOCUMENT, &manifest);
    let previewed =
        compile_ui_source(DOCUMENT_PATH, description.source(), &manifest).expect("the described document compiles");
    // The import's path: markup in, bytes out.
    let shipped = compiled(&manifest);

    assert_eq!(
        previewed.to_bytes(),
        shipped.to_bytes(),
        "one parse and one compiler serve the preview and the package"
    );
    assert_eq!(
        CompiledUIDocument::from_bytes(&shipped.to_bytes()).expect("the bytes are a document"),
        shipped,
        "the bytes carry the whole document, so a mount reads no source again"
    );

    // The document's name is the caller's: the editor names the document it
    // has open, the import names the file it read. It is recorded for
    // diagnostics and provenance and interned last, so it is the only thing
    // two compiles of one document differ by.
    let opened = compile_ui_document("ui document", DOCUMENT, &manifest).expect("the document compiles under any name");
    assert_ne!(opened.to_bytes(), shipped.to_bytes());
    assert_eq!(opened.string(opened.source().document), "ui document");
    assert_eq!(shipped.string(shipped.source().document), DOCUMENT_PATH);
    assert_eq!(opened.nodes(), shipped.nodes());
    assert_eq!(opened.local_ids(), shipped.local_ids());
    assert_eq!(opened.bindings(), shipped.bindings());
    assert_eq!(opened.packages(), shipped.packages());
    assert_eq!(opened.source().locations, shipped.source().locations);
}

#[test]
fn the_preview_diagnostics_are_the_import_errors() {
    let manifest = manifest_with_package();
    let errors = compile_ui_document(DOCUMENT_PATH, BROKEN, &manifest).expect_err("the document does not import");
    let description = describe_ui_document(DOCUMENT_PATH, BROKEN, &manifest);

    assert!(!description.compiles());
    assert_eq!(
        description.diagnostics(),
        errors.errors(),
        "the editor reports what the import refuses, over the same lines, in the order it was found"
    );
    assert_eq!(description.document(), errors.document());

    let kinds: Vec<&UICompileErrorKind> = errors.errors().iter().map(|error| &error.kind).collect();
    assert_eq!(
        kinds,
        [
            &UICompileErrorKind::UnknownElement {
                tag: "sprocket".to_owned()
            },
            &UICompileErrorKind::TextSlotRequired {
                attribute: "acacia-bind-text".to_owned(),
                tag: "p".to_owned()
            },
        ]
    );
    let lines: Vec<u32> = errors.errors().iter().map(|error| error.line()).collect();
    assert_eq!(lines, [3, 4], "each problem points at the line it is on");

    // A document that does not import is still a document the author is
    // shown: the preview describes what they wrote and says what the manifest
    // does not declare.
    let sprocket = description
        .elements()
        .iter()
        .find(|element| element.tag == "sprocket")
        .expect("the preview describes what the author wrote");
    assert!(!sprocket.is_declared());
    assert_eq!(sprocket.owner, None);
}

#[test]
fn stale_or_authored_bytes_are_refused_rather_than_reparsed() {
    let manifest = manifest_with_package();
    let mut bytes = compiled(&manifest).to_bytes();

    // The envelope is the magic, the format version, and the type name; the
    // payload behind it opens with the schema version as a postcard varint,
    // which is one byte while it is under 128. Bytes from another version of
    // the compiler are rebuilt, never interpreted.
    const ENVELOPE_HEADER: usize = 4 + 2 + 4;
    const MAX_SCHEMA_VERSION_VARINT: [u8; 5] = [0xFF, 0xFF, 0xFF, 0xFF, 0x0F];
    let schema_version = ENVELOPE_HEADER + CompiledUIDocument::TYPE_NAME.len();
    assert_eq!(
        u32::from(bytes[schema_version]),
        COMPILED_UI_DOCUMENT_SCHEMA_VERSION,
        "the payload opens with the schema version it was written under"
    );
    bytes.splice(schema_version..=schema_version, MAX_SCHEMA_VERSION_VARINT);

    let Err(CompiledUIDocumentError::UnsupportedSchemaVersion { found, expected }) =
        CompiledUIDocument::from_bytes(&bytes)
    else {
        panic!("a document from another schema version is refused");
    };
    assert_eq!(found, u32::MAX);
    assert_eq!(expected, COMPILED_UI_DOCUMENT_SCHEMA_VERSION);

    // And there is no falling back to the source. This crate holds the only
    // HTML parse in the engine, so the file an author edits is not something a
    // runtime can read: it is refused as bytes, not compiled on the spot.
    let Err(CompiledUIDocumentError::Decode(reason)) = CompiledUIDocument::from_bytes(DOCUMENT.as_bytes()) else {
        panic!("authored markup is not a compiled document");
    };
    assert!(!reason.to_string().is_empty(), "the refusal says why");
}

#[test]
fn a_document_needs_the_package_selection_it_was_compiled_against() {
    let with_package = manifest_with_package();
    let engine_only = assemble_authoring_manifest(&[]).expect("the engine's own fragments merge");
    assert_ne!(
        with_package.digest(),
        engine_only.digest(),
        "a different package selection is a different authoring surface"
    );
    assert_eq!(
        compiled(&with_package).manifest_digest(),
        with_package.digest(),
        "a document records the inventory it was compiled against"
    );

    // A build that did not select the package has no such element, so the
    // document is refused where it is compiled rather than mounted with an
    // element nothing implements.
    let errors = compile_ui_document(DOCUMENT_PATH, DOCUMENT, &engine_only)
        .expect_err("a build without the package cannot compile the document");
    let kinds: Vec<&UICompileErrorKind> = errors.errors().iter().map(|error| &error.kind).collect();
    assert_eq!(
        kinds,
        [&UICompileErrorKind::UnknownElement {
            tag: "gizmo".to_owned()
        }]
    );

    let description = describe_ui_document(DOCUMENT_PATH, DOCUMENT, &engine_only);
    let gizmo = description
        .elements()
        .iter()
        .find(|element| element.tag == "gizmo")
        .expect("the preview still describes what the author wrote");
    assert!(!gizmo.is_declared());
    assert_eq!(gizmo.owner, None);
    assert!(
        description.packages().is_empty(),
        "an element no selected package declares needs no package"
    );
}
