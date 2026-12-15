const RENAMED_FIELDS_SCRIPT: &str = "ScriptTestAssembly.RenamedFieldsScript";

/// Load `node_file` with the woven `field_map`, attach a fresh
/// `RenamedFieldsScript` to every node, and save the nodes back.
fn attach_renamed_fields_script_and_save(
    assembly_dll: &Path,
    node_file: &acacia_node::NodeFile,
    field_map: FieldMapResource,
) -> acacia_node::NodeFile {
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    // SAFETY: `CreateRenamedFieldsScript` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes no arguments, and the shared runtime
    // stays loaded.
    let create: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(assembly_dll, helper_type, "CreateRenamedFieldsScript")
    }
    .expect("CreateRenamedFieldsScript must be resolvable");
    let type_id = managed_script_type_id(RENAMED_FIELDS_SCRIPT);

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    insert_script_field_metadata(&mut world, field_map);
    acacia_node::register_node_runtime_components(&mut world);
    let registry = acacia_node::NodeComponentRegistry::default();

    acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |scope| {
        let fingerprint = scope.with_mut(|world| script_layout_fingerprint(world, type_id));
        // SAFETY: `RENAMED_FIELDS_SCRIPT` is a `'static` UTF-8 literal, so `name_ptr` and
        // `name_len` (its positive byte length, far below `i32::MAX`) cover exactly its bytes,
        // as the `# Safety` section of `acacia_script_register_type` requires.
        let status = unsafe {
            acacia_script_cs::ffi::script::acacia_script_register_type(
                acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
                fingerprint,
                RENAMED_FIELDS_SCRIPT.as_ptr(),
                RENAMED_FIELDS_SCRIPT.len() as i32,
                CallbackMask::NONE.0,
            )
        };
        assert_eq!(status, acacia_script_cs::StatusCode::Ok);
    })
    .expect("no world is bound");

    let loaded = acacia_node::instantiate_node_file(&mut world, &registry, node_file, None)
        .expect("a node storing former script names or keys must instantiate");
    acacia_node::mark_node_entities(&mut world, &loaded.all_entities);
    let entity_bits = loaded
        .all_entities
        .iter()
        .map(|entity| (entity.generation() as u64) << 32 | entity.index() as u64)
        .collect::<Vec<_>>();
    acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |_| {
        for bits in &entity_bits {
            let handle = create();
            assert_ne!(handle, 0);
            let status = acacia_script_cs::ffi::script::acacia_script_attach(
                acacia_script_cs::types::FfiEntity(*bits),
                acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
                acacia_script_cs::types::FfiGCHandle(handle),
            );
            assert_eq!(status, acacia_script_cs::StatusCode::Ok);
        }
    })
    .expect("no world is bound");

    let saved = acacia_node::save_node(
        &world,
        &registry,
        uuid::Uuid::new_v4(),
        "Renamed",
        &loaded.all_entities,
    )
    .expect("the renamed script nodes must save");

    acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |_| {
        for bits in &entity_bits {
            let status = acacia_script_cs::ffi::script::acacia_script_detach(
                acacia_script_cs::types::FfiEntity(*bits),
                acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
            );
            assert_eq!(status, acacia_script_cs::StatusCode::Ok);
        }
    })
    .expect("no world is bound");
    saved
}

#[test]
fn renamed_native_fields_read_their_former_keys_and_save_the_current_ones() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();

    let type_name = RENAMED_FIELDS_SCRIPT;
    let type_id = managed_script_type_id(type_name);
    let metadata_dir = woven_metadata_dir(&assembly_dll);
    let field_map = acacia_script_fields::field_map::load_named_field_map(&metadata_dir)
        .expect("paired field metadata emitted for the woven fixture must load");
    let entry = field_map
        .get_by_id(type_id.value())
        .expect("real Weaver output must contain RenamedFieldsScript");
    let former = |name: &str| -> Vec<String> {
        entry
            .fields
            .iter()
            .find(|field| field.name == name)
            .map(|field| field.former_names.clone())
            .or_else(|| {
                entry
                    .dynamic_fields
                    .iter()
                    .find(|field| field.name == name)
                    .map(|field| field.former_names.clone())
            })
            .unwrap_or_else(|| panic!("woven field map must contain {name}"))
    };
    assert_eq!(former("Level"), ["OldLevel"]);
    assert_eq!(former("Title"), ["OldTitle"]);
    assert_eq!(
        former("Vitals.Health"),
        ["Vitals.hp", "OldVitals.Health", "OldVitals.hp"]
    );
    assert_eq!(former("Score"), ["OldScore"]);
    assert_eq!(former("Points"), ["OldPoints"]);
    let points = entry
        .dynamic_fields
        .iter()
        .find(|field| field.name == "Points")
        .expect("woven field map must contain Points");
    let leaf_former = |path: &str| -> Vec<String> {
        points
            .element_layout
            .iter()
            .find(|leaf| leaf.path == path)
            .map(|leaf| leaf.former_names.clone())
            .unwrap_or_else(|| panic!("Points must lay out the element leaf {path}"))
    };
    assert_eq!(leaf_former("X"), ["x"]);
    assert!(leaf_former("Y").is_empty());
    let ability = field_map
        .reference_type_by_name("ScriptTestAssembly.RenamedAbility")
        .expect("real Weaver output must contain the RenamedAbility reference type");
    let power = ability
        .field_blob
        .fields
        .iter()
        .find(|field| field.name == "Power");
    assert_eq!(
        power.map(|field| field.former_names.as_slice()),
        Some(&["Strength".to_string()][..])
    );
    let name = ability
        .field_blob
        .dynamic_fields
        .iter()
        .find(|field| field.name == "Name");
    assert_eq!(
        name.map(|field| field.former_names.as_slice()),
        Some(&["Label".to_string()][..])
    );

    let toml = format!(
        r#"[node_file]
id = "{}"
name = "Renamed"
format_version = {NODE_FORMAT}

[[node]]
id = "{}"
name = "Root"
dimension = "general"

[node.scripts."{type_name}"]
OldLevel = 7
OldTitle = "old"
"OldVitals.hp" = 42
Score = 3
OldScore = 99
OldPoints = [{{ x = 5, Y = 6 }}, {{ X = 7, x = 70, Y = 8 }}]
"#,
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4(),
    );
    let node_file = acacia_node::parse_node_file(&toml)
        .expect("a node storing former script keys must satisfy the source schema");

    let saved = attach_renamed_fields_script_and_save(&assembly_dll, &node_file, field_map);
    let script = saved.nodes[0]
        .scripts
        .get(type_name)
        .and_then(|value| value.as_table())
        .expect("the saved node must contain the renamed script");
    assert_eq!(script.get("Level").and_then(|v| v.as_integer()), Some(7));
    assert_eq!(script.get("Title").and_then(|v| v.as_str()), Some("old"));
    assert_eq!(
        script.get("Vitals.Health").and_then(|v| v.as_integer()),
        Some(42)
    );
    assert_eq!(
        script.get("Score").and_then(|v| v.as_integer()),
        Some(3),
        "the current key wins over a former one"
    );
    let points = script
        .get("Points")
        .and_then(|value| value.as_array())
        .expect("the saved node must store Points under its current key");
    let points = points
        .iter()
        .map(|point| {
            let point = point.as_table().expect("a saved Points element is a table");
            let mut keys = point.keys().map(String::as_str).collect::<Vec<_>>();
            keys.sort_unstable();
            assert_eq!(
                keys,
                ["X", "Y"],
                "save writes the current element leaf keys"
            );
            (point["X"].as_integer(), point["Y"].as_integer())
        })
        .collect::<Vec<_>>();
    assert_eq!(
        points,
        [(Some(5), Some(6)), (Some(7), Some(8))],
        "a former leaf key fills the renamed leaf, and the current key wins"
    );
    for old in [
        "OldLevel",
        "OldTitle",
        "OldVitals",
        "OldVitals.hp",
        "OldScore",
        "OldPoints",
    ] {
        assert!(
            !script.contains_key(old),
            "save must drop the former key {old}"
        );
    }
}

#[test]
fn a_scene_naming_a_renamed_script_class_by_its_former_name_attaches_the_renamed_script() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let former_name = "ScriptTestAssembly.FormerFieldsScript";
    let field_map = acacia_script_fields::field_map::load_named_field_map(&woven_metadata_dir(
        &assembly_dll,
    ))
    .expect("paired field metadata emitted for the woven fixture must load");
    assert_eq!(
        field_map.current_script_name(former_name),
        Some(RENAMED_FIELDS_SCRIPT),
        "the behavior manifest carries the class's former name"
    );

    let root = uuid::Uuid::new_v4();
    let toml = format!(
        r#"[node_file]
id = "{}"
name = "Renamed class"
format_version = {NODE_FORMAT}

[[node]]
id = "{root}"
name = "Former"
dimension = "general"

[node.scripts."{former_name}"]
OldLevel = 7
Title = "kept"

[[node]]
id = "{}"
name = "Both"
parent = "{root}"
dimension = "general"

[node.scripts."{former_name}"]
Level = 1
Title = "dropped"

[node.scripts."{RENAMED_FIELDS_SCRIPT}"]
Level = 9
"#,
        uuid::Uuid::new_v4(),
        uuid::Uuid::new_v4(),
    );
    let node_file = acacia_node::parse_node_file(&toml)
        .expect("a node naming a script by its former name must satisfy the source schema");

    let saved = attach_renamed_fields_script_and_save(&assembly_dll, &node_file, field_map);
    assert_eq!(saved.nodes.len(), 2);
    for (name, level, title) in [("Former", 7, "kept"), ("Both", 9, "")] {
        let node = saved
            .nodes
            .iter()
            .find(|node| &*node.name == name)
            .unwrap_or_else(|| panic!("the saved scene must contain {name}"));
        assert_eq!(
            node.scripts.keys().map(String::as_str).collect::<Vec<_>>(),
            [RENAMED_FIELDS_SCRIPT],
            "{name} saves the script under its current name only"
        );
        let script = node.scripts[RENAMED_FIELDS_SCRIPT].as_table().unwrap();
        assert_eq!(
            script.get("Level").and_then(|v| v.as_integer()),
            Some(level),
            "{name}: the former name fills the script, and the current name wins"
        );
        assert_eq!(script.get("Title").and_then(|v| v.as_str()), Some(title));
    }
}
