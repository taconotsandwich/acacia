use acacia_core::__private::collections::{HashMap, HashSet};

use super::test_support::*;
use super::*;

#[cfg(feature = "managed-scripting")]
mod former_script_names;

#[cfg(feature = "managed-scripting")]
#[test]
fn normalizes_node_override_and_added_node_layers_independently() {
    let field_map = canonical_field_map();
    let mut root = node(1, "root", None);
    root.scripts.insert("Game.Script".into(), nested_script(1));

    let mut root_scripts = acacia_binary::Table::new();
    root_scripts.insert("Game.Script".into(), nested_script(2));
    let mut descendant_scripts = acacia_binary::Table::new();
    descendant_scripts.insert("Game.Script".into(), nested_script(3));
    let mut descendant_override = acacia_binary::Table::new();
    descendant_override.insert(
        "scripts".into(),
        acacia_binary::Value::Table(descendant_scripts),
    );
    let mut node_overrides = acacia_binary::Table::new();
    node_overrides.insert(
        Uuid::from_u128(2).to_string(),
        acacia_binary::Value::Table(descendant_override),
    );

    let mut added = node(3, "added", None);
    added.scripts.insert("Game.Script".into(), nested_script(4));
    let added = acacia_binary::to_value(added).unwrap();
    let mut structural = acacia_binary::Table::new();
    structural.insert(
        "added_nodes".into(),
        acacia_binary::Value::Array(vec![added]),
    );

    root.overrides = Some(override_delta(acacia_binary::Table::from_iter([
        ("scripts".into(), acacia_binary::Value::Table(root_scripts)),
        ("nodes".into(), acacia_binary::Value::Table(node_overrides)),
        ("structural".into(), acacia_binary::Value::Table(structural)),
    ])));
    normalize_node_data_script_fields(&mut root, &field_map).unwrap();
    let root = &root;
    assert_eq!(
        root.scripts["Game.Script"].as_table().unwrap()["Settings.Value"].as_integer(),
        Some(1)
    );
    let overrides = root.overrides.as_ref().unwrap();
    assert_eq!(
        overrides["scripts"]["Game.Script"]["Settings.Value"].as_integer(),
        Some(2)
    );
    assert_eq!(
        overrides["nodes"][Uuid::from_u128(2).to_string().as_str()]["scripts"]["Game.Script"]
            ["Settings.Value"]
            .as_integer(),
        Some(3)
    );
    assert_eq!(
        overrides["structural"]["added_nodes"].as_array().unwrap()[0]["scripts"]["Game.Script"]
            ["Settings.Value"]
            .as_integer(),
        Some(4)
    );
}

#[cfg(feature = "managed-scripting")]
#[test]
fn normalizing_nested_fields_preserves_disabled_script_metadata() {
    let field_map = canonical_field_map();
    let mut root = node(1, "root", None);
    let mut script = nested_script(7).as_table().unwrap().clone();
    crate::file::set_component_table_enabled(&mut script, false);
    root.scripts
        .insert("Game.Script".into(), acacia_binary::Value::Table(script));
    let mut file = NodeFile {
        header: header(),
        nodes: vec![root],
    };

    normalize_node_file_script_fields(&mut file, &field_map).unwrap();

    let script = file.nodes[0].scripts["Game.Script"].as_table().unwrap();
    assert_eq!(script["Settings.Value"].as_integer(), Some(7));
    assert!(!script.contains_key("Settings"));
    assert!(!crate::file::component_table_enabled(script));
    assert_eq!(
        script[crate::file::COMPONENT_METADATA_TABLE][crate::file::COMPONENT_ENABLED_FIELD]
            .as_bool(),
        Some(false)
    );
}

#[cfg(feature = "managed-scripting")]
#[test]
fn field_aware_expansion_normalizes_source_and_override_before_merge() {
    let field_map = canonical_field_map();
    let mut source_root = node(10, "source", None);
    source_root
        .scripts
        .insert("Game.Script".into(), nested_script(1));
    source_root.scripts.insert(
        "Unknown.Script".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Keep".into(),
            acacia_binary::Value::String("verbatim".into()),
        )])),
    );
    let source = NodeFile {
        header: header(),
        nodes: vec![source_root],
    };

    let mut instance = instance_of("source.acacia", 20);
    let mut override_fields = acacia_binary::Table::new();
    override_fields.insert("Settings.Value".into(), acacia_binary::Value::Integer(9));
    let mut script_overrides = acacia_binary::Table::new();
    script_overrides.insert(
        "Game.Script".into(),
        acacia_binary::Value::Table(override_fields),
    );
    instance.overrides = Some(override_delta(acacia_binary::Table::from_iter([(
        "scripts".into(),
        acacia_binary::Value::Table(script_overrides),
    )])));
    let world = NodeFile {
        header: header(),
        nodes: vec![instance],
    };
    let mut resolver = MapResolver(HashMap::from([("source.acacia".into(), source)]));

    let (expanded, _) = expand_with_field_map(world, &mut resolver, &field_map).unwrap();
    let script = expanded.nodes[0].scripts["Game.Script"].as_table().unwrap();
    assert_eq!(script["Settings.Value"].as_integer(), Some(9));
    assert!(!script.contains_key("Settings"));
    assert_eq!(
        expanded.nodes[0].scripts["Unknown.Script"]["Keep"].as_str(),
        Some("verbatim")
    );
}

#[cfg(feature = "managed-scripting")]
#[test]
fn field_aware_expansion_applies_overrides_stored_under_a_former_path() {
    let field_map = renamed_field_map(&["Config.Value", "Settings.Amount"]);
    let mut source_root = node(10, "source", None);
    source_root
        .scripts
        .insert("Game.Script".into(), nested_script(1));
    let mut source_child = node(11, "child", Some(10));
    source_child.scripts.insert(
        "Game.Script".into(),
        acacia_binary::Value::Table(table(&[(
            "Settings.Amount",
            acacia_binary::Value::Integer(2),
        )])),
    );
    let source = NodeFile {
        header: header(),
        nodes: vec![source_root, source_child],
    };

    let mut instance = instance_of("source.acacia", 20);
    let mut overrides = script_override(
        "Game.Script",
        table(&[("Config.Value", acacia_binary::Value::Integer(9))]),
    );
    let child_scripts = table(&[(
        "Game.Script",
        acacia_binary::Value::Table(table(&[(
            "Config",
            acacia_binary::Value::Table(table(&[("Value", acacia_binary::Value::Integer(8))])),
        )])),
    )]);
    overrides.insert(
        "nodes".into(),
        acacia_binary::Value::Table(table(&[(
            Uuid::from_u128(11).to_string().as_str(),
            acacia_binary::Value::Table(table(&[(
                "scripts",
                acacia_binary::Value::Table(child_scripts),
            )])),
        )])),
    );
    instance.overrides = Some(overrides);
    let world = NodeFile {
        header: header(),
        nodes: vec![instance],
    };
    let mut resolver = MapResolver(HashMap::from([("source.acacia".into(), source)]));

    let (expanded, _) = expand_with_field_map(world, &mut resolver, &field_map).unwrap();
    for (name, expected) in [("instance", 9), ("child", 8)] {
        let node = expanded
            .nodes
            .iter()
            .find(|node| &*node.name == name)
            .unwrap_or_else(|| panic!("expanded node {name}"));
        let script = node.scripts["Game.Script"].as_table().unwrap();
        assert_eq!(
            script["Settings.Value"].as_integer(),
            Some(expected),
            "{name}"
        );
        assert_eq!(
            script.keys().map(String::as_str).collect::<Vec<_>>(),
            ["Settings.Value"],
            "{name} keeps only the current key"
        );
    }
}

/// Build an instance override whose root `scripts` section carries one
/// entry `name` with the given field table.
fn script_override(name: &str, fields: acacia_binary::Table) -> acacia_binary::Table {
    override_delta(acacia_binary::Table::from_iter([(
        "scripts".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            name.into(),
            acacia_binary::Value::Table(fields),
        )])),
    )]))
}

#[test]
fn is_native_script_name_partitions_by_separator() {
    // Native (Rust) `<crate>::<Type>` names always carry `::`.
    assert!(is_native_script_name("my_game::Player"));
    assert!(is_native_script_name("a::B"));
    // Managed (C#) `Namespace.Type` names never do.
    assert!(!is_native_script_name("Game.Player"));
    assert!(!is_native_script_name("Player"));
    assert!(!is_native_script_name("A.B.C.D"));
}

#[test]
fn native_script_override_replaces_top_level_keys_shallowly() {
    // Prototype native script with a scalar and a nested-table field.
    let mut source_root = node(0x10, "Root", None);
    source_root.scripts.insert(
        "game::Enemy".into(),
        acacia_binary::Value::Table(table(&[
            ("speed", 5.into()),
            ("health", 100.into()),
            (
                "config",
                acacia_binary::Value::Table(table(&[("x", 0.into()), ("y", 0.into())])),
            ),
        ])),
    );
    let source = NodeFile {
        header: header(),
        nodes: vec![source_root],
    };

    // Instance overrides `speed` and `config`; leaves `health` untouched.
    let mut inst = instance_of("p", 0xF0);
    inst.overrides = Some(script_override(
        "game::Enemy",
        table(&[
            ("speed", 9.into()),
            (
                "config",
                acacia_binary::Value::Table(table(&[("x", 1.into())])),
            ),
        ]),
    ));

    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    let script = result.nodes[0].scripts["game::Enemy"].as_table().unwrap();
    assert_eq!(script["speed"].as_integer(), Some(9));
    // Prototype-only top-level key survives.
    assert_eq!(script["health"].as_integer(), Some(100));
    // Nested table is replaced wholesale (shallow), NOT deep-merged: the
    // prototype's `y` is gone because the instance's `config` value wins.
    let config = script["config"].as_table().unwrap();
    assert_eq!(config["x"].as_integer(), Some(1));
    assert!(
        !config.contains_key("y"),
        "native override must replace the nested table wholesale, got {config:?}"
    );
}

#[test]
fn native_script_instance_without_override_preserves_prototype() {
    let mut source_root = node(0x10, "Root", None);
    source_root.scripts.insert(
        "game::Enemy".into(),
        acacia_binary::Value::Table(table(&[("speed", 5.into())])),
    );
    let source = NodeFile {
        header: header(),
        nodes: vec![source_root],
    };
    let inst = instance_of("p", 0xF0);

    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    let script = result.nodes[0].scripts["game::Enemy"].as_table().unwrap();
    assert_eq!(script["speed"].as_integer(), Some(5));
}

#[test]
fn mixed_language_node_routes_each_entry_by_language() {
    // A single prototype node carrying BOTH a managed and a native script,
    // each with a nested-table field.
    let mut source_root = node(0x10, "Root", None);
    source_root.scripts.insert(
        "Game.Managed".into(),
        acacia_binary::Value::Table(table(&[(
            "cfg",
            acacia_binary::Value::Table(table(&[("a", 1.into()), ("b", 2.into())])),
        )])),
    );
    source_root.scripts.insert(
        "game::Native".into(),
        acacia_binary::Value::Table(table(&[(
            "cfg",
            acacia_binary::Value::Table(table(&[("a", 1.into()), ("b", 2.into())])),
        )])),
    );
    let source = NodeFile {
        header: header(),
        nodes: vec![source_root],
    };

    // Override the nested `cfg.a` on both, via the raw (no-field-map) path.
    let mut scripts = acacia_binary::Table::new();
    scripts.insert(
        "Game.Managed".into(),
        acacia_binary::Value::Table(table(&[(
            "cfg",
            acacia_binary::Value::Table(table(&[("a", 9.into())])),
        )])),
    );
    scripts.insert(
        "game::Native".into(),
        acacia_binary::Value::Table(table(&[(
            "cfg",
            acacia_binary::Value::Table(table(&[("a", 9.into())])),
        )])),
    );
    let mut inst = instance_of("p", 0xF0);
    inst.overrides = Some(override_delta(acacia_binary::Table::from_iter([(
        "scripts".into(),
        acacia_binary::Value::Table(scripts),
    )])));

    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    let scripts = &result.nodes[0].scripts;
    // Managed entry: nested table DEEP-merged (b survives).
    let managed_cfg = scripts["Game.Managed"]["cfg"].as_table().unwrap();
    assert_eq!(managed_cfg["a"].as_integer(), Some(9));
    assert_eq!(managed_cfg["b"].as_integer(), Some(2));
    // Native entry: nested table SHALLOW-replaced (b is gone).
    let native_cfg = scripts["game::Native"]["cfg"].as_table().unwrap();
    assert_eq!(native_cfg["a"].as_integer(), Some(9));
    assert!(!native_cfg.contains_key("b"));
}

#[test]
fn expand_all_instances_merges_native_scripts_without_field_map() {
    let mut source_root = node(0x10, "Root", None);
    source_root.scripts.insert(
        "game::Enemy".into(),
        acacia_binary::Value::Table(table(&[("speed", 5.into()), ("health", 100.into())])),
    );
    let source = NodeFile {
        header: header(),
        nodes: vec![source_root],
    };
    let mut inst = instance_of("proto.acacia", 0xF0);
    inst.overrides = Some(script_override(
        "game::Enemy",
        table(&[("speed", 9.into())]),
    ));
    let world = NodeFile {
        header: header(),
        nodes: vec![inst],
    };
    let mut resolver = MapResolver(HashMap::from([("proto.acacia".into(), source)]));

    let (expanded, _) = expand_all_instances(world, &mut resolver).unwrap();
    let script = expanded.nodes[0].scripts["game::Enemy"].as_table().unwrap();
    assert_eq!(script["speed"].as_integer(), Some(9));
    assert_eq!(script["health"].as_integer(), Some(100));
}

#[cfg(feature = "managed-scripting")]
#[test]
fn field_map_path_passes_native_scripts_through_verbatim_and_shallow() {
    // The C# field map does not know native (`::`) scripts; they must survive
    // normalization verbatim and take the shallow native merge, while a
    // managed script on the same node still normalizes + deep-merges.
    let field_map = canonical_field_map();
    let mut source_root = node(0x10, "Root", None);
    source_root
        .scripts
        .insert("Game.Script".into(), nested_script(1));
    source_root.scripts.insert(
        "game::Native".into(),
        acacia_binary::Value::Table(table(&[
            ("speed", 5.into()),
            (
                "cfg",
                acacia_binary::Value::Table(table(&[("a", 1.into()), ("b", 2.into())])),
            ),
        ])),
    );
    let source = NodeFile {
        header: header(),
        nodes: vec![source_root],
    };

    let mut instance = instance_of("source.acacia", 0xF0);
    let mut scripts = acacia_binary::Table::new();
    scripts.insert(
        "Game.Script".into(),
        acacia_binary::Value::Table(table(&[("Settings.Value", 9.into())])),
    );
    // Native override touches only `cfg.a`.
    scripts.insert(
        "game::Native".into(),
        acacia_binary::Value::Table(table(&[(
            "cfg",
            acacia_binary::Value::Table(table(&[("a", 9.into())])),
        )])),
    );
    instance.overrides = Some(override_delta(acacia_binary::Table::from_iter([(
        "scripts".into(),
        acacia_binary::Value::Table(scripts),
    )])));
    let world = NodeFile {
        header: header(),
        nodes: vec![instance],
    };
    let mut resolver = MapResolver(HashMap::from([("source.acacia".into(), source)]));

    let (expanded, _) = expand_with_field_map(world, &mut resolver, &field_map).unwrap();
    let scripts = &expanded.nodes[0].scripts;
    // Managed: normalized to `Settings.Value` and deep-merged.
    let managed = scripts["Game.Script"].as_table().unwrap();
    assert_eq!(managed["Settings.Value"].as_integer(), Some(9));
    assert!(!managed.contains_key("Settings"));
    // Native: verbatim name, scalar overridden, nested `cfg` replaced shallowly.
    let native = scripts["game::Native"].as_table().unwrap();
    assert_eq!(native["speed"].as_integer(), Some(5));
    let cfg = native["cfg"].as_table().unwrap();
    assert_eq!(cfg["a"].as_integer(), Some(9));
    assert!(!cfg.contains_key("b"));
}

#[test]
fn merged_native_script_round_trips_through_binary() {
    let mut source_root = node(0x10, "Root", None);
    source_root.scripts.insert(
        "game::Enemy".into(),
        acacia_binary::Value::Table(table(&[("speed", 5.into()), ("health", 100.into())])),
    );
    let source = NodeFile {
        header: header(),
        nodes: vec![source_root],
    };
    let mut inst = instance_of("p", 0xF0);
    inst.overrides = Some(script_override(
        "game::Enemy",
        table(&[("speed", 9.into())]),
    ));

    let result = expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
    let expanded = NodeFile {
        header: header(),
        nodes: result.nodes,
    };

    let bytes = crate::binary::write_binary(&expanded).unwrap();
    let restored = crate::binary::read_binary(&bytes).unwrap();
    let script = restored.nodes[0].scripts["game::Enemy"].as_table().unwrap();
    assert_eq!(script["speed"].as_integer(), Some(9));
    assert_eq!(script["health"].as_integer(), Some(100));
}

#[cfg(feature = "scripting")]
#[test]
fn native_layers_stored_under_former_keys_merge_into_the_renamed_fields() {
    let mut script_fields = acacia_scripting_core::ScriptReferenceFieldRegistry::new();
    script_fields
        .register_script("game::Enemy", Vec::new())
        .unwrap();
    script_fields.register_former_keys(
        "game::Enemy",
        vec![
            ("speed".into(), vec!["pace".into()]),
            ("health".into(), vec!["hp".into()]),
        ],
    );
    let mut source_root = node(0x10, "Root", None);
    source_root.scripts.insert(
        "game::Enemy".into(),
        acacia_binary::Value::Table(table(&[("speed", 5.into()), ("hp", 100.into())])),
    );
    let source = NodeFile {
        header: header(),
        nodes: vec![source_root],
    };
    let mut inst = instance_of("proto.acacia", 0xF0);
    inst.overrides = Some(script_override(
        "game::Enemy",
        table(&[("pace", 9.into()), ("health", 50.into())]),
    ));
    let world = NodeFile {
        header: header(),
        nodes: vec![inst],
    };
    let mut resolver = MapResolver(HashMap::from([("proto.acacia".into(), source)]));

    let schemas = ScriptSchemas {
        #[cfg(feature = "managed-scripting")]
        field_map: None,
        script_fields: &script_fields,
    };
    let (expanded, _) = expand_all_instances_with_schemas(world, &mut resolver, schemas).unwrap();
    let script = expanded.nodes[0].scripts["game::Enemy"].as_table().unwrap();
    assert_eq!(
        script,
        &table(&[("speed", 9.into()), ("health", 50.into())]),
        "each override applies to the renamed field and no former key survives"
    );
}
