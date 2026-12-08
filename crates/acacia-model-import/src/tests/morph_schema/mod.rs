use super::*;
use crate::document::ModelNode;
use acacia_core::NodePose3D;

fn mesh_node(name: &str, mesh: usize) -> ModelNode {
    ModelNode {
        name: name.to_owned(),
        stable_key: format!("{name}/{mesh}"),
        transform: NodePose3D::IDENTITY,
        parent: None,
        attachment: NodeAttachment::Mesh { mesh },
    }
}

fn bone_node(name: &str) -> ModelNode {
    ModelNode {
        name: name.to_owned(),
        stable_key: name.to_owned(),
        transform: NodePose3D::IDENTITY,
        parent: None,
        attachment: NodeAttachment::None,
    }
}

fn document(nodes: Vec<ModelNode>) -> ModelDocument {
    ModelDocument {
        nodes,
        ..ModelDocument::default()
    }
}

fn names(targets: &[&str]) -> Vec<String> {
    targets.iter().map(|target| (*target).to_string()).collect()
}

fn overrides<const N: usize>(entries: [(&str, &str); N]) -> BTreeMap<String, String> {
    entries
        .into_iter()
        .map(|(node, class)| (node.to_owned(), class.to_owned()))
        .collect()
}

/// Two morph-bearing meshes rendered by two nodes produce two schemas that name
/// their own node and derive distinct class names.
#[test]
fn two_morph_meshes_derive_distinct_class_names_from_their_node_names() {
    let doc = document(vec![bone_node("root"), mesh_node("Head", 0), mesh_node("body mesh", 1)]);

    let schemas = build_morph_binding_schemas(
        &doc,
        "hero_avatar",
        &BTreeMap::new(),
        &[(0, names(&["Smile", "Blink"])), (1, names(&["Inflate"]))],
    )
    .expect("two distinct nodes bind without collision");

    assert_eq!(schemas.len(), 2);
    assert_eq!(schemas[0].mesh_index, 0);
    assert_eq!(schemas[0].node_name, "Head");
    assert_eq!(schemas[0].class_name, "HeroAvatarHeadMorphs");
    assert_eq!(schemas[0].targets, names(&["Smile", "Blink"]));
    assert_eq!(schemas[1].mesh_index, 1);
    assert_eq!(schemas[1].node_name, "body mesh");
    assert_eq!(schemas[1].class_name, "HeroAvatarBodyMeshMorphs");
}

/// The node name is the *lowest-indexed* node rendering the mesh, so a mesh
/// instanced under several nodes still resolves to one deterministic name.
#[test]
fn node_name_is_the_lowest_indexed_node_rendering_the_mesh() {
    let doc = document(vec![
        bone_node("root"),
        mesh_node("Primary", 0),
        mesh_node("Duplicate", 0),
    ]);

    assert_eq!(morph_render_node_name(&doc, 0), "Primary");
}

/// A mesh no node renders still needs a stable name to build a class from.
#[test]
fn unrendered_mesh_falls_back_to_its_index() {
    let doc = document(vec![mesh_node("Head", 0)]);

    assert_eq!(morph_render_node_name(&doc, 3), "Mesh3");
}

/// Derivation repairs what it can: the fold drops separators and a leading
/// digit is prefixed, exactly as the generator repairs a property name.
#[test]
fn derived_class_names_fold_and_repair_like_the_generator() {
    assert_eq!(
        derive_morph_class_name("hero_avatar", "head-mesh"),
        "HeroAvatarHeadMeshMorphs"
    );
    assert_eq!(derive_morph_class_name("3d_hero", "head"), "_3dHeroHeadMorphs");
    assert_eq!(derive_morph_class_name("", ""), "Morphs");
    assert!(is_csharp_identifier(&derive_morph_class_name("9!!", "###")));
}

#[test]
fn csharp_identifier_rules_reject_keywords_and_bad_starts() {
    assert!(is_csharp_identifier("HeroHeadMorphs"));
    assert!(is_csharp_identifier("_3dHeroMorphs"));
    assert!(!is_csharp_identifier("3dHeroMorphs"));
    assert!(!is_csharp_identifier("Hero.Head"));
    assert!(!is_csharp_identifier(""));
    assert!(!is_csharp_identifier("static"));
    assert!(!is_csharp_identifier("yield"));
}

/// An override keyed by node name replaces the derived class name outright.
#[test]
fn settings_override_replaces_the_derived_class_name() {
    let doc = document(vec![mesh_node("Head", 0), mesh_node("Body", 1)]);

    let schemas = build_morph_binding_schemas(
        &doc,
        "hero",
        &overrides([("Head", "FaceRig")]),
        &[(0, names(&["Smile"])), (1, names(&["Inflate"]))],
    )
    .expect("an override that is a valid identifier binds");

    assert_eq!(schemas[0].class_name, "FaceRig");
    assert_eq!(
        schemas[1].class_name, "HeroBodyMorphs",
        "an un-overridden node keeps its derived name"
    );
}

/// An override still has to be a C# identifier -- the generator cannot emit a
/// class named `2Face`, `Face-Rig`, or `class`.
#[test]
fn override_that_is_not_a_csharp_identifier_is_rejected() {
    let doc = document(vec![mesh_node("Head", 0)]);

    for rejected in ["2Face", "Face-Rig", "Face Rig", "class", "record", ""] {
        let error = build_morph_binding_schemas(
            &doc,
            "hero",
            &overrides([("Head", rejected)]),
            &[(0, names(&["Smile"]))],
        )
        .expect_err("an invalid override must be an import error");
        let message = error.to_string();
        assert!(
            message.contains("is not a valid C# identifier") && message.contains("Head"),
            "the error must name the node and the rule, got {message}"
        );
    }
}

/// Two same-named nodes would generate two classes of the same name in one
/// compilation unit. That is a hard import error, not a warning.
#[test]
fn colliding_class_names_are_an_import_error() {
    let doc = document(vec![mesh_node("Head", 0), mesh_node("Head", 1)]);

    let error = build_morph_binding_schemas(
        &doc,
        "hero",
        &BTreeMap::new(),
        &[(0, names(&["Smile"])), (1, names(&["Blink"]))],
    )
    .expect_err("two nodes deriving one class name must fail the import");

    let message = error.to_string();
    assert!(
        message.contains("HeroHeadMorphs") && message.contains("Head"),
        "the error must name both nodes and the class, got {message}"
    );
}

/// An override can collide with a derived name just as easily.
#[test]
fn override_colliding_with_a_derived_name_is_an_import_error() {
    let doc = document(vec![mesh_node("Head", 0), mesh_node("Body", 1)]);

    let error = build_morph_binding_schemas(
        &doc,
        "hero",
        &overrides([("Body", "HeroHeadMorphs")]),
        &[(0, names(&["Smile"])), (1, names(&["Inflate"]))],
    )
    .expect_err("an override colliding with a derived name must fail the import");

    assert!(error.to_string().contains("HeroHeadMorphs"));
}

/// A model with no morph-bearing mesh derives no schema at all.
#[test]
fn a_model_without_morphs_derives_no_schema() {
    let doc = document(vec![mesh_node("Head", 0)]);

    let schemas = build_morph_binding_schemas(&doc, "hero", &BTreeMap::new(), &[])
        .expect("no morph-bearing mesh yields no schema");

    assert!(schemas.is_empty());
}

/// The descriptor is the generator's input, so pin its exact text.
#[test]
fn descriptor_renders_the_documented_toml() {
    let schema = MorphBindingSchema {
        mesh_index: 0,
        node_name: "Head".to_owned(),
        class_name: "LapwingHeadMorphs".to_owned(),
        targets: names(&["vrc.v_aa", "vrc.v_ih"]),
    };

    let rendered = render_morph_binding_descriptor("characters/lapwing.fbx", &schema);

    assert_eq!(
        rendered,
        concat!(
            "type = \"acacia.animation3d.morphbinding\"\n",
            "class_name = \"LapwingHeadMorphs\"\n",
            "model = \"characters/lapwing.fbx\"\n",
            "node = \"Head\"\n",
            "\n",
            "[[targets]]\n",
            "name = \"vrc.v_aa\"\n",
            "\n",
            "[[targets]]\n",
            "name = \"vrc.v_ih\"\n",
        )
    );
}

/// Blend shape names come from the authoring tool, so they can carry the two
/// characters a basic string has to escape -- and the reader on the other side
/// only understands basic strings, so quoting must never switch style.
#[test]
fn descriptor_escapes_quotes_and_backslashes_in_names() {
    let schema = MorphBindingSchema {
        mesh_index: 0,
        node_name: "He\"ad".to_owned(),
        class_name: "HeroHeadMorphs".to_owned(),
        targets: vec!["say \"ah\"".to_owned(), "back\\slash".to_owned()],
    };

    let rendered = render_morph_binding_descriptor("models\\hero.fbx", &schema);

    assert!(rendered.contains("model = \"models\\\\hero.fbx\"\n"), "{rendered}");
    assert!(rendered.contains("node = \"He\\\"ad\"\n"), "{rendered}");
    assert!(rendered.contains("name = \"say \\\"ah\\\"\"\n"), "{rendered}");
    assert!(rendered.contains("name = \"back\\\\slash\"\n"), "{rendered}");

    let parsed: toml::Value = toml::from_str(&rendered).expect("the descriptor must be valid TOML");
    assert_eq!(parsed["node"].as_str(), Some("He\"ad"));
    assert_eq!(parsed["targets"][0]["name"].as_str(), Some("say \"ah\""));
    assert_eq!(parsed["targets"][1]["name"].as_str(), Some("back\\slash"));
}

/// A name mangled with a control character would otherwise make the whole
/// descriptor unparseable rather than just carrying an odd name.
#[test]
fn descriptor_escapes_control_characters_in_names() {
    let schema = MorphBindingSchema {
        mesh_index: 0,
        node_name: "Head".to_owned(),
        class_name: "HeroHeadMorphs".to_owned(),
        targets: vec!["two\nlines".to_owned(), "bell\u{7}".to_owned()],
    };

    let rendered = render_morph_binding_descriptor("hero.fbx", &schema);

    assert!(rendered.contains("name = \"two\\nlines\"\n"), "{rendered}");
    assert!(rendered.contains("name = \"bell\\u0007\"\n"), "{rendered}");
    let parsed: toml::Value = toml::from_str(&rendered).expect("the descriptor must be valid TOML");
    assert_eq!(parsed["targets"][0]["name"].as_str(), Some("two\nlines"));
}

#[test]
fn descriptor_escapes_tab_characters_in_target_names() {
    let schema = MorphBindingSchema {
        mesh_index: 0,
        node_name: "Head".to_owned(),
        class_name: "HeroHeadMorphs".to_owned(),
        targets: vec!["tab\there".to_owned(), "cr\rhere".to_owned()],
    };

    let rendered = render_morph_binding_descriptor("hero.fbx", &schema);

    assert!(rendered.contains("name = \"tab\\there\"\n"), "{rendered}");
    assert!(rendered.contains("name = \"cr\\rhere\"\n"), "{rendered}");
    let parsed: toml::Value = toml::from_str(&rendered).expect("the descriptor must be valid TOML");
    assert_eq!(parsed["targets"][0]["name"].as_str(), Some("tab\there"));
    assert_eq!(parsed["targets"][1]["name"].as_str(), Some("cr\rhere"));
}

/// A morph set with no target still describes a class, so the descriptor keeps
/// its header rather than rendering nothing.
#[test]
fn descriptor_without_targets_renders_only_its_header() {
    let schema = MorphBindingSchema {
        mesh_index: 2,
        node_name: "Head".to_owned(),
        class_name: "HeroHeadMorphs".to_owned(),
        targets: Vec::new(),
    };

    let rendered = render_morph_binding_descriptor("hero.fbx", &schema);

    assert!(!rendered.contains("[[targets]]"), "{rendered}");
    assert!(rendered.ends_with("node = \"Head\"\n"), "{rendered}");
}
