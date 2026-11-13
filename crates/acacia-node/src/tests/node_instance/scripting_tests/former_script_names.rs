use super::*;

const FORMER: &str = "Game.OldScript";
const CURRENT: &str = "Game.Script";

/// [`canonical_field_map`] whose `Game.Script` was once named `Game.OldScript`.
fn renamed_script_field_map() -> acacia_scripting_core::field_map::FieldMapResource {
    let mut field_map = canonical_field_map();
    field_map.register_former_script_name(FORMER.into(), CURRENT.into());
    field_map
}

fn scripts(entries: &[(&str, i64)]) -> acacia_binary::Table {
    entries
        .iter()
        .map(|(name, value)| ((*name).to_owned(), nested_script(*value)))
        .collect()
}

fn script_names(scripts: &acacia_binary::Table) -> Vec<&str> {
    scripts.keys().map(String::as_str).collect()
}

fn settings_value(scripts: &acacia_binary::Table) -> Option<i64> {
    scripts[CURRENT]["Settings.Value"].as_integer()
}

#[test]
fn every_layer_naming_a_renamed_script_by_its_former_name_applies_to_the_renamed_script() {
    let field_map = renamed_script_field_map();
    let mut source_root = node(0x10, "Root", None);
    source_root.scripts = scripts(&[(FORMER, 1)]);
    let mut source_child = node(0x11, "Child", Some(0x10));
    source_child.scripts = scripts(&[(FORMER, 5)]);
    let source = NodeFile {
        header: header(),
        nodes: vec![source_root, source_child],
    };

    let mut added = node(0x30, "Added", None);
    added.scripts = scripts(&[(FORMER, 2), (CURRENT, 3)]);
    let mut instance = instance_of("source.acacia", 0xF0);
    instance.overrides = Some(override_delta(table(&[
        (
            "scripts",
            acacia_binary::Value::Table(scripts(&[(FORMER, 9)])),
        ),
        (
            "structural",
            acacia_binary::Value::Table(table(&[
                (
                    "removed_scripts",
                    acacia_binary::Value::Table(table(&[(
                        &Uuid::from_u128(0x11).to_string(),
                        acacia_binary::Value::Array(vec![FORMER.into(), CURRENT.into()]),
                    )])),
                ),
                (
                    "added_nodes",
                    acacia_binary::Value::Array(vec![acacia_binary::to_value(added).unwrap()]),
                ),
            ])),
        ),
    ])));
    let world = NodeFile {
        header: header(),
        nodes: vec![instance],
    };
    let mut resolver = MapResolver(HashMap::from([("source.acacia".into(), source)]));

    let (expanded, _) = expand_with_field_map(world, &mut resolver, &field_map).unwrap();
    let named = |name: &str| {
        expanded
            .nodes
            .iter()
            .find(|node| &*node.name == name)
            .unwrap_or_else(|| panic!("the expansion must contain {name}"))
    };
    let root = &expanded.nodes[0];
    assert_eq!(script_names(&root.scripts), [CURRENT]);
    assert_eq!(
        settings_value(&root.scripts),
        Some(9),
        "an override under the former name applies to the renamed script"
    );
    assert!(
        named("Child").scripts.is_empty(),
        "a removal under the former name removes the renamed script"
    );
    let added = named("Added");
    assert_eq!(script_names(&added.scripts), [CURRENT]);
    assert_eq!(
        settings_value(&added.scripts),
        Some(3),
        "the current name wins and the former table is dropped"
    );
}

#[test]
fn removals_naming_a_renamed_script_twice_keep_one_current_name() {
    let field_map = renamed_script_field_map();
    let mut root = node(1, "root", None);
    root.overrides = Some(override_delta(table(&[(
        "structural",
        acacia_binary::Value::Table(table(&[(
            "removed_scripts",
            acacia_binary::Value::Table(table(&[(
                SELF_KEY,
                acacia_binary::Value::Array(vec![
                    FORMER.into(),
                    "Game.Other".into(),
                    CURRENT.into(),
                ]),
            )])),
        )])),
    )])));

    normalize_node_data_script_fields(&mut root, &field_map).unwrap();

    let removed = OverrideDelta::new(root.overrides.as_ref())
        .unwrap()
        .removed_scripts(SELF_KEY);
    assert_eq!(removed, [CURRENT, "Game.Other"]);
}
