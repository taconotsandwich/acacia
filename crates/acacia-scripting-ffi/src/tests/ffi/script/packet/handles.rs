use super::support::*;

#[test]
fn install_handles_distinguishes_candidate_existing_winner_and_alias_rejection() {
    let mut fixture = Fixture::new(false);
    let first_owner = fixture.insert_reference();
    let second_owner = fixture.insert_reference();
    let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let first_graph = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let installed = exchange(install_packet(
        &[InstallHandleRecord {
            owner: first_owner,
            expected_graph_revision: first_graph,
            candidate_gc_handle: 0x1111,
        }],
        520,
    ));
    assert_eq!(installed.header().status, PacketStatus::Ok);
    assert_eq!(installed.header().used_bytes, 88);
    let installed_result = installed
        .records::<InstallHandleResult>(64, 1, "installed handle result")
        .unwrap()[0];
    assert_eq!(installed_result.winner_gc_handle, 0x1111);
    assert_eq!(
        installed_result.flags,
        INSTALL_HANDLE_RESULT_FLAG_INSTALLED_CANDIDATE
    );
    assert!(installed.header().storage_epoch > initial_epoch);

    let existing = exchange(install_packet(
        &[InstallHandleRecord {
            owner: first_owner,
            expected_graph_revision: installed_result.graph_revision,
            candidate_gc_handle: 0x2222,
        }],
        521,
    ));
    assert_eq!(existing.header().status, PacketStatus::Ok);
    let existing_result = existing
        .records::<InstallHandleResult>(64, 1, "existing handle result")
        .unwrap()[0];
    assert_eq!(existing_result.winner_gc_handle, 0x1111);
    assert_eq!(
        existing_result.flags,
        INSTALL_HANDLE_RESULT_FLAG_EXISTING_WINNER
    );
    assert_eq!(
        existing_result.graph_revision,
        installed_result.graph_revision
    );
    assert_eq!(
        existing.header().storage_epoch,
        installed.header().storage_epoch
    );

    let before_alias = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let alias = exchange(install_packet(
        &[InstallHandleRecord {
            owner: second_owner,
            expected_graph_revision: before_alias,
            candidate_gc_handle: 0x1111,
        }],
        522,
    ));
    assert_eq!(alias.header().status, PacketStatus::HandleRejected);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert_eq!(table.graph_revision(), before_alias);
    assert_eq!(
        table
            .get(acacia_scripting_core::ReferenceId::new(second_owner.reference_id).unwrap())
            .unwrap()
            .gc_handle()
            .0,
        0
    );
}

#[test]
fn install_handles_rejects_a_live_script_gc_handle_candidate() {
    let mut fixture = Fixture::new(false);
    let reference_owner = fixture.insert_reference();
    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let rejected = exchange(install_packet(
        &[InstallHandleRecord {
            owner: reference_owner,
            expected_graph_revision: graph_revision,
            candidate_gc_handle: 1,
        }],
        523,
    ));
    assert_eq!(rejected.header().status, PacketStatus::HandleRejected);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert_eq!(table.graph_revision(), graph_revision);
    assert_eq!(
        table
            .get(ReferenceId::new(reference_owner.reference_id).unwrap())
            .unwrap()
            .gc_handle()
            .0,
        0
    );
}

#[test]
fn live_handles_rejects_an_existing_script_reference_alias() {
    let mut fixture = Fixture::new(false);
    let reference_owner = fixture.insert_reference();
    fixture
        .world
        .get_component_mut::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .try_install_gc_handle(
            ReferenceId::new(reference_owner.reference_id).unwrap(),
            GCHandle(1),
        )
        .unwrap();

    let failure = live_handles(&fixture.world).unwrap_err();
    assert_eq!(failure.status, PacketStatus::Internal);
}

#[test]
fn live_handles_rejects_duplicate_script_slot_handles() {
    let mut fixture = Fixture::new(false);
    let alias_entity = fixture.world.spawn();
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            alias_entity,
            ScriptTypeId(TYPE_A),
            ManagedScriptEntry::new(
                ScriptSlot::new(
                    GCHandle(1),
                    FfiEntity::from(alias_entity).0,
                    CallbackMask::NONE,
                ),
                vec![0; 8],
            ),
            8,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(
        &mut fixture.world,
        alias_entity,
        ScriptTypeId(TYPE_A),
        true,
    );

    let failure = live_handles(&fixture.world).unwrap_err();
    assert_eq!(failure.status, PacketStatus::Internal);
}

#[test]
fn attach_rejects_a_gc_handle_owned_by_another_script_atomically() {
    let mut fixture = Fixture::new(false);
    fixture.world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(capture_retirement_dispatch),
    });
    fixture
        .world
        .remove_resource::<ActiveManagedDispatchSerial>();
    let target = fixture.world.spawn();
    let dispatch_revision = fixture
        .world
        .resource::<ScriptTypeMap>()
        .dispatch_revision();
    fixture
        .world
        .insert_resource(crate::systems::ScriptDispatchIndex::empty(
            dispatch_revision,
        ));
    fixture
        .world
        .register_component::<PendingScriptFields>("PendingScriptFields");
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("Packet.TestA".to_owned(), b"sentinel = true".to_vec());
    fixture.world.add_component(target, pending);

    let status = unsafe {
        crate::ffi::script::acacia_script_attach_to_world(
            &mut fixture.world,
            FfiEntity::from(target),
            FfiScriptTypeId(TYPE_A),
            FfiGCHandle(1),
        )
    };

    assert_eq!(status, StatusCode::InvalidHandle);
    assert!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .get(target, ScriptTypeId(TYPE_A))
            .is_none()
    );
    assert!(
        fixture
            .world
            .resource::<crate::systems::ScriptDispatchIndex>()
            .is_empty()
    );
    assert_eq!(
        fixture
            .world
            .get_component::<PendingScriptFields>(target)
            .unwrap()
            .scripts
            .get("Packet.TestA")
            .map(Vec::as_slice),
        Some(b"sentinel = true".as_slice())
    );
}

#[test]
fn attach_rejects_a_gc_handle_owned_by_a_live_reference_atomically() {
    let mut fixture = Fixture::new(false);
    fixture.world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(capture_retirement_dispatch),
    });
    fixture
        .world
        .remove_resource::<ActiveManagedDispatchSerial>();
    let reference_id = install_reference_handle(&mut fixture);
    let target = fixture.world.spawn();
    let dispatch_revision = fixture
        .world
        .resource::<ScriptTypeMap>()
        .dispatch_revision();
    fixture
        .world
        .insert_resource(crate::systems::ScriptDispatchIndex::empty(
            dispatch_revision,
        ));
    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();

    let status = unsafe {
        crate::ffi::script::acacia_script_attach_to_world(
            &mut fixture.world,
            FfiEntity::from(target),
            FfiScriptTypeId(TYPE_A),
            FfiGCHandle(0xfeed),
        )
    };

    assert_eq!(status, StatusCode::InvalidHandle);
    assert!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .get(target, ScriptTypeId(TYPE_A))
            .is_none()
    );
    assert!(
        fixture
            .world
            .resource::<crate::systems::ScriptDispatchIndex>()
            .is_empty()
    );
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert_eq!(table.graph_revision(), graph_revision);
    assert_eq!(
        table.get(reference_id).unwrap().gc_handle(),
        GCHandle(0xfeed)
    );
}
