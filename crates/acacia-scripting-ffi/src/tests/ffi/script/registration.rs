use super::support::*;

#[test]
fn register_type_success() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let status = register_type(TYPE_ID);
        assert_eq!(status, StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn register_field_blob_aligns_user_field_size() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let status = scope.with_mut(|world| {
            register_field_blob_layout(world, ScriptTypeId::from(TYPE_ID), 1, 16)
        });
        assert_eq!(status, StatusCode::Ok);

        let tid = ScriptTypeId::from(TYPE_ID);
        scope.with_mut(|world| {
            let map = world.resource::<ScriptTypeMap>();
            assert_eq!(map.user_field_size(tid), 1);
            assert_eq!(map.field_blob_size(tid), 16);
            assert_eq!(map.field_blob_alignment(tid), 16);
        });
    })
    .expect("no world is bound");
}

#[test]
fn register_field_blob_zero_size_registers_no_storage_layout() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let status = scope.with_mut(|world| {
            register_field_blob_layout(world, ScriptTypeId::from(TYPE_ID), 0, 16)
        });
        assert_eq!(status, StatusCode::Ok);

        let tid = ScriptTypeId::from(TYPE_ID);
        scope.with_mut(|world| {
            let map = world.resource::<ScriptTypeMap>();
            assert_eq!(map.field_blob_size(tid), 0);
            assert_eq!(map.field_blob_alignment(tid), 1);
        });
    })
    .expect("no world is bound");
}

#[test]
fn identical_type_reregistration_reuses_native_storage_metadata() {
    let mut world = setup_world();
    world.insert_resource(empty_blob_field_map(8, 8));
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = scope.with_mut(|world| world.spawn());
        let type_id = ScriptTypeId::from(TYPE_ID);
        assert_eq!(
            acacia_script_attach(FfiEntity::from(entity), TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        let fixed = 0x0123_4567_89ab_cdefu64.to_le_bytes();
        scope.with_mut(|world| {
            world
                .resource_mut::<ManagedScriptStore>()
                .fixed_fields_mut(entity, type_id)
                .expect("managed script entry")
                .copy_from_slice(&fixed);
        });
        let schema =
            scope.with_mut(|world| world.resource::<FieldMapResource>().reference_schema());
        scope.with_mut(ScriptReferenceTable::register);
        scope.with_mut(|world| world.add_component(entity, ScriptReferenceTable::new(schema)));
        let reference_owner = scope.with_mut(|world| {
            world
                .get_component::<ScriptReferenceTable>(entity)
                .expect("reference table")
                .owner()
        });
        let registry_len = scope.with_mut(|world| world.component_registry().iter().count());

        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        scope.with_mut(|world| {
            let script_types = world.resource::<ScriptTypeMap>();
            assert_eq!(script_types.field_blob_size(type_id), fixed.len());
            assert_eq!(script_types.field_blob_alignment(type_id), 8);
        });
        scope.with_mut(|world| assert_eq!(world.component_registry().iter().count(), registry_len));
        scope.with_mut(|world| assert_eq!(script_fixed_fields(world, entity, TYPE_ID), fixed));
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<ScriptReferenceTable>(entity)
                    .expect("reference table after re-registration")
                    .owner(),
                reference_owner
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn mismatched_blob_reregistration_fails_without_mutating_native_storage() {
    let mut world = setup_world();
    world.insert_resource(empty_blob_field_map(8, 8));
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = scope.with_mut(|world| world.spawn());
        let type_id = ScriptTypeId::from(TYPE_ID);
        assert_eq!(
            acacia_script_attach(FfiEntity::from(entity), TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        let fixed = 0xfedc_ba98_7654_3210u64.to_le_bytes();
        scope.with_mut(|world| {
            world
                .resource_mut::<ManagedScriptStore>()
                .fixed_fields_mut(entity, type_id)
                .expect("managed script entry")
                .copy_from_slice(&fixed);
        });
        let registry_len = scope.with_mut(|world| world.component_registry().iter().count());

        scope.with_mut(|world| {
            assert_eq!(
                register_field_blob_layout(world, type_id, 16, 8),
                StatusCode::InvalidArgument
            );
        });

        scope.with_mut(|world| {
            let script_types = world.resource::<ScriptTypeMap>();
            assert_eq!(script_types.field_blob_size(type_id), fixed.len());
            assert_eq!(script_types.field_blob_alignment(type_id), 8);
        });
        scope.with_mut(|world| assert_eq!(world.component_registry().iter().count(), registry_len));
        scope.with_mut(|world| assert_eq!(script_fixed_fields(world, entity, TYPE_ID), fixed));
    })
    .expect("no world is bound");
}

#[test]
fn register_type_refuses_an_id_a_rust_script_already_claims() {
    let mut world = setup_world();
    let mut claims = NativeScriptClaims::new();
    claims.insert(ScriptTypeId::from(TYPE_ID), "my_game::TestScript");
    world.insert_resource(claims);
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::InvalidArgument);

        let error = acacia_scripting_core::error_buffer::peek_last_error();
        assert!(
            error.contains(FIELD_MAP_SCRIPT_NAME) && error.contains("my_game::TestScript"),
            "the refusal must name both claimants: {error}"
        );
        scope.with_mut(|world| {
            assert!(
                !world
                    .resource::<ScriptTypeMap>()
                    .is_registration_registered(ScriptTypeId::from(TYPE_ID)),
                "a refused registration must leave the id unregistered"
            );
        });

        // The reload path stages into a registration set instead of registering
        // straight away, and the claim holds there too - so the colliding id never
        // reaches the staged set the commit would promote.
        assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
        assert_eq!(register_type(TYPE_ID), StatusCode::InvalidArgument);
        scope.with_mut(|world| {
            assert!(
                !world
                    .resource::<ScriptTypeMap>()
                    .is_registration_registered(ScriptTypeId::from(TYPE_ID))
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn register_type_accepts_an_id_no_rust_script_claims() {
    let mut world = setup_world();
    let mut claims = NativeScriptClaims::new();
    claims.insert(ScriptTypeId::from(TYPE_ID), "my_game::TestScript");
    world.insert_resource(claims);
    enter_world(&mut world, |scope| {
        let unclaimed = FfiScriptTypeId(TYPE_ID.0 + 1);
        assert_eq!(register_type(unclaimed), StatusCode::Ok);
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<ScriptTypeMap>()
                    .is_registration_registered(ScriptTypeId::from(unclaimed))
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn register_type_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        // SAFETY: the `# Safety` contract does not list a null `name_ptr`, but the export's first
        // argument check (`name_ptr.is_null() || name_len <= 0`) returns `InvalidArgument` before
        // the pointer is turned into a slice, so the null pointer and zero length are never read.
        let status = unsafe {
            acacia_script_register_type(TYPE_ID, TEST_LAYOUT_FINGERPRINT, std::ptr::null(), 0, 0xFF)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn register_type_negative_len_returns_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let name = "x";
        // SAFETY: `name` is a live one-byte literal, but the `# Safety` contract requires a
        // non-negative `name_len`; the export's `name_len <= 0` check returns `InvalidArgument`
        // before any read, so the -1 length is never used to build a slice.
        let status = unsafe {
            acacia_script_register_type(TYPE_ID, TEST_LAYOUT_FINGERPRINT, name.as_ptr(), -1, 0xFF)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn field_map_load_rejects_nonempty_metadata_before_script_registration() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let type_id = field_map_script_type_id();
        let entry =
            acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                type_id: type_id.0,
                layout_fingerprint: 0,
                network_schema_id: 0,
                blob_size: 12,
                blob_alignment: 16,
                fields: Vec::new(),
                dynamic_fields: Vec::new(),
                default_blob: vec![0; 12],
                dynamic_defaults: Vec::new(),
            })
            .expect("seal canonical v1 field-map fixture");
        let path = write_field_map(
            std::slice::from_ref(&entry),
            &[(FIELD_MAP_SCRIPT_NAME, type_id.0)],
        );
        let status = call_field_map_load(&path);
        remove_field_map_pair(&path);
        assert_eq!(status, StatusCode::InternalError);
        scope.with_mut(|world| assert!(world.get_resource::<FieldMapResource>().is_none()));
    })
    .expect("no world is bound");
}

#[test]
fn field_map_load_after_register_updates_layout() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let type_id = field_map_script_type_id();
        let entry =
            acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                type_id: type_id.0,
                layout_fingerprint: 0,
                network_schema_id: 0,
                blob_size: 32,
                blob_alignment: 32,
                fields: Vec::new(),
                dynamic_fields: Vec::new(),
                default_blob: vec![0; 32],
                dynamic_defaults: Vec::new(),
            })
            .expect("seal canonical v1 field-map fixture");
        assert_eq!(
            register_type_with_metadata(type_id, FIELD_MAP_SCRIPT_NAME, entry.layout_fingerprint),
            StatusCode::Ok
        );
        let tid = ScriptTypeId::from(type_id);
        scope.with_mut(|world| {
            assert_eq!(world.resource::<ScriptTypeMap>().user_field_size(tid), 0)
        });
        let path = write_field_map(
            std::slice::from_ref(&entry),
            &[(FIELD_MAP_SCRIPT_NAME, type_id.0)],
        );
        let status = call_field_map_load(&path);
        remove_field_map_pair(&path);
        assert_eq!(
            status,
            StatusCode::Ok,
            "{}",
            acacia_scripting_core::error_buffer::peek_last_error()
        );

        let (_, expected_total) = field_map_layout(32, 32);
        scope.with_mut(|world| {
            let map = world.resource::<ScriptTypeMap>();
            assert_eq!(map.user_field_size(tid), 32);
            assert_eq!(map.field_blob_size(tid), expected_total);
        });
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<FieldMapResource>()
                    .get_by_name("TestScript")
                    .is_some()
            );
        });
    })
    .expect("no world is bound");
}
