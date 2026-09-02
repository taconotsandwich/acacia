//! The morph binding descriptor the emitter writes beside each morph set.
//!
//! The bytes here are the input of a C# source generator that runs outside this
//! workspace, so the assertion is deliberately on the exact text rather than on
//! a re-parse: a reformat that still parses would still break the generator.

use acacia_core::AssetId;
use acacia_model_import::MORPH_BINDING_TYPE_NAME;

use super::{by_subasset, emit, no_lod_settings, rigged_document};

/// The morph-bearing mesh 0 is rendered by node `MeshA` of `Hero.fbx`, so the
/// descriptor names that node and derives `HeroMeshAMorphs`.
#[test]
fn morph_bearing_mesh_emits_a_binding_descriptor() {
    let doc = rigged_document();
    // Held by value: `Emitted` owns the temporary output directory, so
    // destructuring it away would delete the descriptor before it is read.
    let emitted = emit(&doc, &no_lod_settings());

    let outputs = by_subasset(&emitted.result);
    let binding = outputs
        .get("morphbinding/0.acaciadata")
        .expect("a morph-bearing mesh emits a binding descriptor");

    assert_eq!(
        binding.asset_id,
        AssetId::subasset(emitted.asset_id, "morphbinding/0.acaciadata")
    );
    assert_eq!(binding.type_name, MORPH_BINDING_TYPE_NAME);
    assert!(
        binding.dependencies.is_empty(),
        "the descriptor is generator input, not a consumer of the morph set"
    );

    let bytes = std::fs::read(&binding.output_path).expect("the descriptor is written to disk");
    assert_eq!(
        String::from_utf8(bytes).expect("the descriptor is UTF-8"),
        concat!(
            "type = \"acacia.animation3d.morphbinding\"\n",
            "class_name = \"HeroMeshAMorphs\"\n",
            "model = \"models/Hero.fbx\"\n",
            "node = \"MeshA\"\n",
            "\n",
            "[[targets]]\n",
            "name = \"smile\"\n",
        )
    );
}

/// Mesh 1 carries no morph target, so it gets no descriptor -- one per
/// morph-bearing node, not one per mesh.
#[test]
fn a_mesh_without_morphs_emits_no_descriptor() {
    let doc = rigged_document();
    let emitted = emit(&doc, &no_lod_settings());

    let bindings = emitted
        .result
        .outputs
        .iter()
        .filter(|output| output.type_name == MORPH_BINDING_TYPE_NAME)
        .count();
    assert_eq!(bindings, 1);
}

/// A per-node override in the import settings replaces the derived class name
/// without touching anything else in the descriptor.
#[test]
fn a_settings_override_renames_the_generated_class() {
    let doc = rigged_document();
    let mut settings = no_lod_settings();
    settings
        .morph_bindings
        .insert("MeshA".to_string(), "HeroFace".to_string());

    let emitted = emit(&doc, &settings);

    let outputs = by_subasset(&emitted.result);
    let binding = outputs
        .get("morphbinding/0.acaciadata")
        .expect("the override does not change the fragment");
    let text = std::fs::read_to_string(&binding.output_path).unwrap();

    assert!(text.contains("class_name = \"HeroFace\"\n"), "{text}");
    assert!(text.contains("node = \"MeshA\"\n"), "{text}");
}
