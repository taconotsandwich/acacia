#[test]
fn managed_awake_reads_authored_fixed_and_default_dynamic_native_fields() {
    use acacia_script_fields::PendingScriptFields;
    use acacia_script_fields::field_map::{DYNAMIC_TAG_STRING, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldEntry, FieldMapResource};

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    // SAFETY: `CreateAwakeFieldReader` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let create: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "CreateAwakeFieldReader")
    }
    .expect("CreateAwakeFieldReader must be resolvable");
    // SAFETY: `ResetAwakeFieldReader` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let reset: extern "C" fn() = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "ResetAwakeFieldReader")
    }
    .expect("ResetAwakeFieldReader must be resolvable");
    // SAFETY: `GetAwakeObservedSpeed` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let observed_speed: extern "C" fn() -> f32 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "GetAwakeObservedSpeed")
    }
    .expect("GetAwakeObservedSpeed must be resolvable");
    // SAFETY: `AwakeObservedDefaultLabel` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let observed_default_label: extern "C" fn() -> i32 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "AwakeObservedDefaultLabel")
    }
    .expect("AwakeObservedDefaultLabel must be resolvable");

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());

    let type_name = "ScriptTestAssembly.AwakeFieldReader";
    let type_id = managed_script_type_id(type_name);
    let label = b"awake-default";
    let mut label_default = (label.len() as i32).to_le_bytes().to_vec();
    label_default.extend_from_slice(label);
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_script_fields::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: type_id.value(),
            layout_fingerprint: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                type_tag: 0,
                ecs_offset: 0,
                name: "Speed".to_string(),
            }],
            dynamic_fields: vec![DynamicFieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "Label".to_string(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: 2.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: vec![DynamicFieldDefault {
                name: "Label".to_string(),
                bytes: label_default,
            }],
        })
        .expect("seal canonical v1 field-map fixture"),
    ]));

    PendingScriptFields::register(&mut world);
    let entity = world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        type_name.to_string(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::from([(
            "Speed".to_string(),
            acacia_binary::Value::Float(7.25),
        )])).unwrap(),
    );
    world.add_component(entity, pending);

    acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |scope| {
        let mask = CallbackMask(CallbackMask::CB_AWAKE | CallbackMask::CB_DESTROY);
        let fingerprint = scope.with_mut(|world| script_layout_fingerprint(world, type_id));
        // SAFETY: `type_name` is the `'static` UTF-8 literal for `AwakeFieldReader` bound above, so
        // `name_ptr` and `name_len` (its positive byte length, far below `i32::MAX`) cover exactly
        // its bytes, as the `# Safety` section of `acacia_script_register_type` requires; the
        // registry copies the name.
        let register_status = unsafe {
            acacia_script_cs::ffi::script::acacia_script_register_type(
                acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
                fingerprint,
                type_name.as_ptr(),
                type_name.len() as i32,
                mask.0,
            )
        };
        assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);

        reset();
        let gc_handle = create();
        assert_ne!(gc_handle, 0);
        let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
        let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
            acacia_script_cs::types::FfiEntity(entity_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
            acacia_script_cs::types::FfiGCHandle(gc_handle),
        );
        assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);
        assert_eq!(observed_speed(), 7.25);
        assert_eq!(observed_default_label(), 1);

        let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
            acacia_script_cs::types::FfiEntity(entity_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
        );
        assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn managed_rmw_preserves_reentrant_siblings_and_updates_array_element_once() {
    use acacia_script_fields::field_map::{DYNAMIC_TAG_I32, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldEntry, FieldMapResource};

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    // SAFETY: `CreateRmwFieldScript` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let create: extern "C" fn() -> u64 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "CreateRmwFieldScript") }
            .expect("CreateRmwFieldScript must be resolvable");
    // SAFETY: `ResetRmwFieldScript` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let reset: extern "C" fn() =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "ResetRmwFieldScript") }
            .expect("ResetRmwFieldScript must be resolvable");
    // SAFETY: `RmwFieldScriptObserved` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let observed: extern "C" fn() -> i32 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "RmwFieldScriptObserved")
    }
    .expect("RmwFieldScriptObserved must be resolvable");

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());

    let type_name = "ScriptTestAssembly.RmwFieldScript";
    let type_id = managed_script_type_id(type_name);
    let mut position_default = Vec::new();
    position_default.extend_from_slice(&1f32.to_le_bytes());
    position_default.extend_from_slice(&2f32.to_le_bytes());
    position_default.extend_from_slice(&3f32.to_le_bytes());
    let mut counters_default = 2i32.to_le_bytes().to_vec();
    counters_default.extend_from_slice(&10i32.to_le_bytes());
    counters_default.extend_from_slice(&20i32.to_le_bytes());
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_script_fields::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: type_id.value(),
            layout_fingerprint: 0,
            blob_size: 12,
            blob_alignment: 4,
            fields: vec![FieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                type_tag: 9,
                ecs_offset: 0,
                name: "Position".to_string(),
            }],
            dynamic_fields: vec![DynamicFieldEntry { former_names: Vec::new(),
                replication: Default::default(),
                kind: DynamicFieldKind::Array,
                element_tag: DYNAMIC_TAG_I32,
                key_tag: 0,
                value_tag: 0,
                name: "Counters".to_string(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: position_default,
            dynamic_defaults: vec![DynamicFieldDefault {
                name: "Counters".to_string(),
                bytes: counters_default,
            }],
        })
        .expect("seal canonical v1 field-map fixture"),
    ]));

    let entity = world.spawn();
    let entity_bits = acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |scope| {
        let mask = CallbackMask(
            CallbackMask::CB_START | CallbackMask::CB_UPDATE | CallbackMask::CB_DESTROY,
        );
        let fingerprint = scope.with_mut(|world| script_layout_fingerprint(world, type_id));
        // SAFETY: `type_name` is the `'static` UTF-8 literal for `RmwFieldScript` bound above;
        // `name_ptr` and `name_len` are its pointer and positive byte length (far below
        // `i32::MAX`), which is exactly what the `# Safety` section of
        // `acacia_script_register_type` asks for.
        let register_status = unsafe {
            acacia_script_cs::ffi::script::acacia_script_register_type(
                acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
                fingerprint,
                type_name.as_ptr(),
                type_name.len() as i32,
                mask.0,
            )
        };
        assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);

        reset();
        let gc_handle = create();
        assert_ne!(gc_handle, 0);
        let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
        let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
            acacia_script_cs::types::FfiEntity(entity_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
            acacia_script_cs::types::FfiGCHandle(gc_handle),
        );
        assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);

        entity_bits
    })
    .expect("no world is bound");
    script_update(&mut world, 0.016);
    assert_eq!(
        observed(),
        0b11_1111,
        "RMW observation bits are X, Y, unchanged Z, array value, single index evaluation, and caught RHS throw",
    );

    acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |_| {
        let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
            acacia_script_cs::types::FfiEntity(entity_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
        );
        assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn managed_math_collections_hydrate_and_preserve_native_value_semantics() {
    use acacia_script_fields::field_map::{DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldMapResource};
    fn encode_vectors<const N: usize>(values: &[[f32; N]]) -> Vec<u8> {
        let mut bytes = (values.len() as i32).to_le_bytes().to_vec();
        for value in values {
            for component in value {
                bytes.extend_from_slice(&component.to_le_bytes());
            }
        }
        bytes
    }

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    // SAFETY: `CreateMathCollectionScript` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let create: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "CreateMathCollectionScript")
    }
    .expect("CreateMathCollectionScript must be resolvable");
    // SAFETY: `ResetMathCollectionScript` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let reset: extern "C" fn() = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "ResetMathCollectionScript")
    }
    .expect("ResetMathCollectionScript must be resolvable");
    // SAFETY: `MathCollectionScriptObserved` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let observed: extern "C" fn() -> i32 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "MathCollectionScriptObserved")
    }
    .expect("MathCollectionScriptObserved must be resolvable");

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());

    let type_name = "ScriptTestAssembly.MathCollectionScript";
    let type_id = managed_script_type_id(type_name);
    let mut rotations_default = 1i32.to_le_bytes().to_vec();
    for component in [0f32, 2f32] {
        rotations_default.extend_from_slice(&component.to_le_bytes());
    }
    for component in [0.1f32, 0.2f32, 0.3f32, 0.9f32] {
        rotations_default.extend_from_slice(&component.to_le_bytes());
    }
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_script_fields::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: type_id.value(),
            layout_fingerprint: 0,
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: vec![
                DynamicFieldEntry { former_names: Vec::new(),
                    replication: Default::default(),
                    kind: DynamicFieldKind::Array,
                    element_tag: DYNAMIC_TAG_VECTOR2,
                    key_tag: 0,
                    value_tag: 0,
                    name: "Points".to_string(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
                DynamicFieldEntry { former_names: Vec::new(),
                    replication: Default::default(),
                    kind: DynamicFieldKind::List,
                    element_tag: DYNAMIC_TAG_VECTOR3,
                    key_tag: 0,
                    value_tag: 0,
                    name: "Path".to_string(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
                DynamicFieldEntry { former_names: Vec::new(),
                    replication: Default::default(),
                    kind: DynamicFieldKind::Dictionary,
                    element_tag: 0,
                    key_tag: DYNAMIC_TAG_VECTOR2,
                    value_tag: DYNAMIC_TAG_QUATERNION,
                    name: "Rotations".to_string(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
                DynamicFieldEntry { former_names: Vec::new(),
                    replication: Default::default(),
                    kind: DynamicFieldKind::Set,
                    element_tag: DYNAMIC_TAG_VECTOR4,
                    key_tag: 0,
                    value_tag: 0,
                    name: "Seen".to_string(),
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
            ],
            default_blob: Vec::new(),
            dynamic_defaults: vec![
                DynamicFieldDefault {
                    name: "Points".to_string(),
                    bytes: encode_vectors(&[[1f32, 2f32], [3f32, 4f32]]),
                },
                DynamicFieldDefault {
                    name: "Path".to_string(),
                    bytes: encode_vectors(&[[5f32, 6f32, 7f32]]),
                },
                DynamicFieldDefault {
                    name: "Rotations".to_string(),
                    bytes: rotations_default,
                },
                DynamicFieldDefault {
                    name: "Seen".to_string(),
                    bytes: encode_vectors(&[[1f32, 2f32, 3f32, 4f32]]),
                },
            ],
        })
        .expect("seal canonical v1 field-map fixture"),
    ]));

    let entity = world.spawn();
    let entity_bits = acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |scope| {
        let mask = CallbackMask(
            CallbackMask::CB_START | CallbackMask::CB_UPDATE | CallbackMask::CB_DESTROY,
        );
        let fingerprint = scope.with_mut(|world| script_layout_fingerprint(world, type_id));
        // SAFETY: `type_name` is the `'static` UTF-8 literal for `MathCollectionScript` bound
        // above; its pointer and positive byte length (far below `i32::MAX`) are passed as
        // `name_ptr`/`name_len`, meeting the `# Safety` section of `acacia_script_register_type`,
        // and the registry copies the name.
        let register_status = unsafe {
            acacia_script_cs::ffi::script::acacia_script_register_type(
                acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
                fingerprint,
                type_name.as_ptr(),
                type_name.len() as i32,
                mask.0,
            )
        };
        assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);

        reset();
        let gc_handle = create();
        assert_ne!(gc_handle, 0);
        let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
        let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
            acacia_script_cs::types::FfiEntity(entity_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
            acacia_script_cs::types::FfiGCHandle(gc_handle),
        );
        assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);

        entity_bits
    })
    .expect("no world is bound");
    script_update(&mut world, 0.016);
    let store = world.resource::<ManagedScriptStore>();
    let rotations = &store
        .dynamic_fields(entity)
        .expect("dynamic script fields must be present")
        .get(type_id.value(), "Rotations")
        .expect("rotation dictionary must be present")
        .bytes;
    assert_eq!(rotations.len(), 4 + 8 + 16);
    assert_eq!(
        f32::from_le_bytes(rotations[12..16].try_into().unwrap()),
        9f32,
        "dictionary indexer assignment must replace the native quaternion value",
    );
    assert_eq!(
        observed(),
        0x7ff,
        "math collection bits cover native defaults, signed-zero vector keys, direct replacement, persisted mutations, remove/add, and NaN set equality",
    );
    drop(store);

    acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |_| {
        let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
            acacia_script_cs::types::FfiEntity(entity_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
        );
        assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
    })
    .expect("no world is bound");
}
