use super::support::*;

#[test]
fn physics_reverse_scope_commits_visible_rid_and_epoch_changes_for_collision_and_trigger() {
    for collision in [true, false] {
        let mut fixture = Fixture::new(false);
        let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
        fixture
            .world
            .remove_resource::<ActiveManagedDispatchSerial>()
            .unwrap();
        fixture.world.insert_resource(ScriptDispatcher {
            dispatch_packet: Some(reverse_physics_transaction),
        });
        fixture
            .world
            .insert_resource(ManagedDispatchState::default());
        fixture
            .world
            .insert_resource(ManagedDispatchTransactionCleanup::new(
                abort_expired_transactions,
            ));
        REVERSE_TRANSACTION_OWNER.with(|owner| owner.set(Some(fixture.owner_a)));

        let batch = if collision {
            DispatchControlBatch::Collision3D {
                entries: vec![DispatchCollisionBatchEntry {
                    gc_handle: 1,
                    entity_bits: fixture.owner_a.entity_bits,
                    other_entity_bits: fixture.owner_a.entity_bits,
                    contacts_count: 1,
                    impulse0: 2.0,
                    impulse1: 0.0,
                    kind: 0,
                }],
                contacts: vec![DispatchContactPoint3D {
                    position_x: 1.0,
                    position_y: 2.0,
                    position_z: 3.0,
                    normal_x: 0.0,
                    normal_y: 1.0,
                    normal_z: 0.0,
                    penetration: 0.25,
                    impulse: 4.0,
                }],
            }
        } else {
            DispatchControlBatch::Trigger3D {
                entries: vec![DispatchTriggerEntry {
                    gc_handle: 1,
                    entity_bits: fixture.owner_a.entity_bits,
                    other_entity_bits: fixture.owner_a.entity_bits,
                    kind: 2,
                }],
            }
        };

        REVERSE_TRANSACTION_OK.store(false, Ordering::SeqCst);
        assert!(crate::systems::run_script_dispatch_scope(
            &mut fixture.world,
            |world| {
                assert!(dispatch_controls(world, &[batch]));
            }
        ));
        assert!(REVERSE_TRANSACTION_OK.load(Ordering::SeqCst));
        assert!(
            fixture
                .world
                .get_resource::<ActiveManagedDispatchSerial>()
                .is_none()
        );
        let reference_id = u64::from_le_bytes(fixture.fixed_a().try_into().unwrap());
        assert_ne!(reference_id, 0);
        let table = fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap();
        assert!(
            table
                .get(acacia_scripting_core::ReferenceId::new(reference_id).unwrap())
                .is_some()
        );
        assert!(fixture.world.resource::<ScriptStorageEpoch>().get() > initial_epoch);
    }

    REVERSE_TRANSACTION_OWNER.with(|owner| owner.set(None));
}

#[test]
fn dispatch_expiry_aborts_unfinished_transactions_without_visible_changes() {
    let mut fixture = Fixture::new(false);
    let initial_fixed = fixture.fixed_a();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();
    let prepared = exchange(prepare_packet(fixture.owner_a, 1, 20, 512));
    let transaction_id = prepared.header().transaction_id;
    assert_ne!(transaction_id, 0);

    abort_expired_transactions(&mut fixture.world, DISPATCH_SERIAL);
    let missing = exchange(transaction_header(
        Opcode::FetchPrepared,
        21,
        transaction_id,
        256,
    ));
    assert_eq!(missing.header().status, PacketStatus::TransactionNotFound);
    assert_eq!(fixture.fixed_a(), initial_fixed);
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .is_none()
    );
    assert!(drain_mutations(&mut fixture.world).is_empty());
}

#[test]
fn active_transaction_limit_is_enforced_without_mutating_sources() {
    let mut fixture = Fixture::new(false);
    let mut owners = vec![fixture.owner_a];
    for _ in 1..=64 {
        owners.push(fixture.add_script_a_entity());
    }
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();
    for (index, owner) in owners.iter().take(64).enumerate() {
        let response = exchange(prepare_packet(*owner, 1, 100 + index as u64, 512));
        assert_eq!(response.header().status, PacketStatus::Ok);
    }
    let limited = exchange(prepare_packet(owners[64], 1, 200, 512));
    assert_eq!(limited.header().status, PacketStatus::LimitExceeded);
    for owner in owners {
        assert!(
            fixture
                .world
                .get_component::<ScriptReferenceTable>(entity_from_bits(owner.entity_bits))
                .is_none()
        );
    }
}

#[test]
fn malformed_and_stale_prepare_responses_match_return_status_and_fatality() {
    let mut fixture = Fixture::new(false);
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let stale = exchange_with_return(prepare_packet(fixture.owner_a, 2, 300, 512));
    assert_eq!(stale.0, u32::from(PacketStatus::RevisionConflict));
    assert_eq!(stale.1.header().status, PacketStatus::RevisionConflict);
    assert_ne!(stale.1.header().flags & PACKET_FLAG_FATAL, 0);
    assert_eq!(stale.1.header().record_count, 0);
    assert_ne!(stale.1.header().payload_length, 0);

    let mut malformed = prepare_packet(fixture.owner_a, 1, 301, 512);
    let mut source = PrepareSourceRecord::decode(&malformed[64..160]).unwrap();
    source.patches_offset = 168;
    source.patch_count = 1;
    malformed[64..160].fill(0);
    malformed[64..112].copy_from_slice(&owner_bytes(source.owner));
    malformed[112..120].copy_from_slice(&source.expected_owner_revision.to_le_bytes());
    malformed[120..128].copy_from_slice(&source.expected_graph_revision.to_le_bytes());
    malformed[128..136].copy_from_slice(&source.external_table_owner_id.to_le_bytes());
    malformed[136..140].copy_from_slice(&source.patches_offset.to_le_bytes());
    malformed[140..144].copy_from_slice(&source.patch_count.to_le_bytes());
    let malformed = exchange_with_return(malformed);
    assert_eq!(malformed.0, u32::from(PacketStatus::InvalidPacket));
    assert_eq!(malformed.1.header().status, PacketStatus::InvalidPacket);
    assert_eq!(malformed.1.header().flags & PACKET_FLAG_FATAL, 0);
    assert_ne!(malformed.1.header().payload_length, 0);
}
