use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr::enter_world_ptr;
use acacia_scripting_core::field_map::{
    DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FieldBlobEntry,
    FieldEntry, FieldMapMetadata, FieldMapResource, ReferenceBinding, ReferenceContract,
    ReferenceContractId, ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry,
    SerializedTypeOwnerKind, DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING, FIELD_TAG_REFERENCE_RID,
};
use acacia_scripting_core::managed_dispatch::{
    dispatch_controls, ActiveManagedDispatchSerial, DispatchCollisionBatchEntry,
    DispatchControlBatch, ManagedDispatchState, ManagedDispatchTransactionCleanup,
};
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_packet::transaction::PreparedTransactionState;
use acacia_scripting_core::script_packet::wire::{
    AdoptionIdentity, AdoptionNode, CommitBody, CommitHandleRecord, CommitReceipt, Digest128,
    DispatchContactPoint3D, DispatchControlRecord, DispatchTriggerEntry, DynamicFieldRecord,
    FetchQuery, InstallHandleRecord, InstallHandleResult, MutationPatch, NonReferencePatch, Opcode,
    OwnerKey, OwnerRevisionRecord, OwnerSnapshot, PacketHeader, PacketStatus, PacketView,
    PatchOwnerRecord, PatchResult, PrepareReceipt, PrepareSourceRecord, PreparedPlanHeader,
    ReferenceRole, ResolvedReferenceRecord, RetirementIdentity, ScriptDispatchControl, WireRecord,
    DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES, DYNAMIC_FIELD_FLAG_IS_NULL,
    FETCH_FLAG_ALL_DYNAMIC_FIELDS, FETCH_FLAG_FIXED_BLOB, FETCH_FLAG_METADATA_ONLY,
    FETCH_FLAG_RESOLVE_REFERENCES, INSTALL_HANDLE_RESULT_FLAG_EXISTING_WINNER,
    INSTALL_HANDLE_RESULT_FLAG_INSTALLED_CANDIDATE, PACKET_FLAG_FATAL, PACKET_FLAG_RESPONSE,
    PACKET_FLAG_UNCHANGED, PACKET_HEADER_BYTES, PATCH_FLAG_DETACHED_REFERENCE_IDS,
    RESOLVED_REFERENCE_FLAG_NULL,
};
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{
    DynamicFieldValue, FfiEntity, FfiGCHandle, FfiScriptTypeId, ManagedScriptEntry,
    ManagedScriptStore, PendingScriptFields, ReferenceId, ReferencePayload, ScriptReferenceTable,
    ScriptSlot, StatusCode,
};

use super::install::live_handles;
use super::owner::entity_from_bits;
use super::transaction::PreparedTransactionRegistry;
use super::{abort_expired_transactions, acacia_script_exchange};
use crate::ffi::script::fields::register_field_blob_layout;

const TYPE_A: u64 = 0x1001;
const TYPE_B: u64 = 0x1002;
const REFERENCE_TYPE: u64 = 0x2001;
const DISPATCH_SERIAL: u64 = 41;

thread_local! {
    static REVERSE_TRANSACTION_OWNER: Cell<Option<OwnerKey>> = const { Cell::new(None) };
    static RETIREMENT_DISPATCH_EPOCH: Cell<u64> = const { Cell::new(0) };
}

static REVERSE_TRANSACTION_OK: AtomicBool = AtomicBool::new(false);
static REVERSE_TRANSACTION_REQUEST: AtomicU64 = AtomicU64::new(10_000);

unsafe extern "C" fn reverse_physics_transaction(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet)
        .expect("valid physics reverse packet")
        .header();
    let completed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let view = PacketView::decode_request(packet).unwrap();
        let controls = view
            .records::<DispatchControlRecord>(
                request.records_offset,
                request.record_count,
                "physics transaction controls",
            )
            .unwrap();
        assert_eq!(controls.len(), 1);
        assert!(matches!(
            controls[0].control,
            ScriptDispatchControl::Collision3D | ScriptDispatchControl::Trigger3D
        ));
        let owner = REVERSE_TRANSACTION_OWNER.with(Cell::get).unwrap();
        let request_id = REVERSE_TRANSACTION_REQUEST.fetch_add(4, Ordering::SeqCst);
        let reference_layout = acacia_scripting_core::ffi::access::read_world(|world| {
            world
                .resource::<FieldMapResource>()
                .reference_schema()
                .reference_layout_id(REFERENCE_TYPE)
                .unwrap()
                .get()
        })
        .unwrap();
        let prepare = exchange(prepare_adoption_packet(
            owner,
            1,
            1,
            1,
            reference_layout,
            request_id,
        ));
        assert_eq!(prepare.header().status, PacketStatus::Ok);
        let transaction_id = prepare.header().transaction_id;
        let receipt = prepare
            .records::<PrepareReceipt>(64, 1, "reverse prepare receipt")
            .unwrap()[0];
        let fetched = exchange(transaction_header(
            Opcode::FetchPrepared,
            request_id + 1,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ));
        assert_eq!(fetched.header().status, PacketStatus::Ok);
        let plan = fetched
            .records::<PreparedPlanHeader>(64, 1, "reverse prepared plan")
            .unwrap()[0];
        let adoption = fetched
            .records::<AdoptionIdentity>(
                plan.adoptions_offset,
                plan.adoption_count,
                "reverse adoption identity",
            )
            .unwrap()[0];
        let retirement_digest = acacia_scripting_core::ffi::access::read_world(|world| {
            world
                .resource::<PreparedTransactionRegistry>()
                .get(transaction_id)
                .unwrap()
                .transaction
                .retirement_digest()
        })
        .unwrap();
        let committed = exchange(commit_packet(
            receipt.plan_digest,
            Digest128 {
                low: retirement_digest.low(),
                high: retirement_digest.high(),
            },
            transaction_id,
            request_id + 2,
            0,
            &[CommitHandleRecord {
                local_reference_id: adoption.local_reference_id,
                flags: 0,
                gc_handle: 0xabc0 + request_id,
                table_owner_id: adoption.table_owner_id,
                final_reference_id: adoption.final_reference_id,
                concrete_type_id: adoption.concrete_type_id,
                layout_id: adoption.layout_id,
            }],
        ));
        assert_eq!(committed.header().status, PacketStatus::Ok);
    }))
    .is_ok();
    REVERSE_TRANSACTION_OK.store(completed, Ordering::SeqCst);

    packet.fill(0);
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(PacketStatus::Ok)
}

unsafe extern "C" fn capture_retirement_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = {
        let view = PacketView::decode_request(packet).expect("valid retirement dispatch request");
        let header = view.header();
        let controls = view
            .records::<DispatchControlRecord>(
                header.records_offset,
                header.record_count,
                "retirement controls",
            )
            .expect("retirement controls");
        assert_eq!(controls.len(), 1);
        assert_eq!(controls[0].control, ScriptDispatchControl::RetireReferences);
        let retirements = view
            .records::<RetirementIdentity>(
                controls[0].entries_offset,
                controls[0].entry_count,
                "retirement identities",
            )
            .expect("retirement identities");
        assert_eq!(retirements.len(), 1);
        RETIREMENT_DISPATCH_EPOCH.with(|epoch| epoch.set(header.storage_epoch));
        header
    };
    packet.fill(0);
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(PacketStatus::Ok)
}

struct Fixture {
    world: World,
    entity: Entity,
    owner_a: OwnerKey,
    owner_b: Option<OwnerKey>,
}

impl Fixture {
    fn new(two_scripts: bool) -> Self {
        let type_ids = if two_scripts {
            vec![TYPE_A, TYPE_B]
        } else {
            vec![TYPE_A]
        };
        let metadata = field_map_metadata(&type_ids);
        let layout_fingerprint = |type_id| {
            metadata
                .script_types
                .iter()
                .find(|entry| entry.type_id == type_id)
                .expect("packet fixture layout")
                .layout_fingerprint
        };
        let mut world = World::new();
        ScriptReferenceTable::register(&mut world);

        let mut types = ScriptTypeMap::new();
        types.register(
            ScriptTypeId(TYPE_A),
            "Packet.TestA".to_owned(),
            layout_fingerprint(TYPE_A),
            CallbackMask::NONE,
        );
        if two_scripts {
            types.register(
                ScriptTypeId(TYPE_B),
                "Packet.TestB".to_owned(),
                layout_fingerprint(TYPE_B),
                CallbackMask::NONE,
            );
        }
        world.insert_resource(types);
        assert_eq!(
            register_field_blob_layout(&mut world, ScriptTypeId(TYPE_A), 8, 8),
            StatusCode::Ok
        );
        if two_scripts {
            assert_eq!(
                register_field_blob_layout(&mut world, ScriptTypeId(TYPE_B), 8, 8),
                StatusCode::Ok
            );
        }
        let fields = FieldMapResource::from_metadata(metadata);
        let layout_a = fields.script_packet_layout_id(TYPE_A).unwrap();
        let layout_b = two_scripts.then(|| fields.script_packet_layout_id(TYPE_B).unwrap());
        world.insert_resource(fields);
        world.insert_resource(ScriptStorageEpoch::default());
        world.insert_resource(ActiveManagedDispatchSerial::new(DISPATCH_SERIAL).unwrap());
        world.insert_resource(ManagedScriptStore::new());

        let entity = world.spawn();
        let entity_bits = FfiEntity::from(entity).0;
        world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                entity,
                ScriptTypeId(TYPE_A),
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(1), entity_bits, CallbackMask::NONE),
                    vec![0; 8],
                ),
                8,
            )
            .unwrap();
        if two_scripts {
            world
                .resource_mut::<ManagedScriptStore>()
                .insert(
                    entity,
                    ScriptTypeId(TYPE_B),
                    ManagedScriptEntry::new(
                        ScriptSlot::new(GCHandle(2), entity_bits, CallbackMask::NONE),
                        vec![0; 8],
                    ),
                    8,
                )
                .unwrap();
        }
        let attachment_a = world
            .resource::<ManagedScriptStore>()
            .get(entity, ScriptTypeId(TYPE_A))
            .unwrap()
            .attachment_identity();
        let attachment_b = two_scripts.then(|| {
            world
                .resource::<ManagedScriptStore>()
                .get(entity, ScriptTypeId(TYPE_B))
                .unwrap()
                .attachment_identity()
        });
        Self {
            world,
            entity,
            owner_a: OwnerKey::script(entity_bits, TYPE_A, layout_a, attachment_a).unwrap(),
            owner_b: layout_b.zip(attachment_b).map(|(layout, attachment)| {
                OwnerKey::script(entity_bits, TYPE_B, layout, attachment).unwrap()
            }),
        }
    }

    fn add_script_a_entity(&mut self) -> OwnerKey {
        let entity = self.world.spawn();
        let entity_bits = FfiEntity::from(entity).0;
        self.world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                entity,
                ScriptTypeId(TYPE_A),
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(3), entity_bits, CallbackMask::NONE),
                    vec![0; 8],
                ),
                8,
            )
            .unwrap();
        OwnerKey::script(
            entity_bits,
            TYPE_A,
            self.world
                .resource::<FieldMapResource>()
                .script_packet_layout_id(TYPE_A)
                .unwrap(),
            self.world
                .resource::<ManagedScriptStore>()
                .get(entity, ScriptTypeId(TYPE_A))
                .unwrap()
                .attachment_identity(),
        )
        .unwrap()
    }

    fn fixed_a(&self) -> Vec<u8> {
        self.world
            .resource::<ManagedScriptStore>()
            .get(self.entity, ScriptTypeId(TYPE_A))
            .unwrap()
            .fixed_fields()
            .to_vec()
    }

    fn dynamic_a(&self) -> Option<Vec<u8>> {
        self.world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(self.entity)
            .and_then(|fields| fields.get(TYPE_A, "DynamicTarget"))
            .map(|value| value.bytes.clone())
    }

    fn insert_reference(&mut self) -> OwnerKey {
        if self
            .world
            .get_component::<ScriptReferenceTable>(self.entity)
            .is_none()
        {
            let schema = self.world.resource::<FieldMapResource>().reference_schema();
            let mut table = ScriptReferenceTable::new(schema);
            table.bind_entity(self.entity).unwrap();
            self.world.add_component(self.entity, table);
        }
        let table = self
            .world
            .get_component_mut::<ScriptReferenceTable>(self.entity)
            .unwrap();
        let reference_id = table
            .insert(
                REFERENCE_TYPE,
                ReferencePayload::new(vec![0; 16], BTreeMap::new()),
            )
            .unwrap();
        let entry = table.get(reference_id).unwrap();
        OwnerKey::reference(
            FfiEntity::from(self.entity).0,
            entry.concrete_type_id(),
            entry.layout_id().get(),
            table.owner().get(),
            reference_id.get(),
        )
        .unwrap()
    }
}

fn install_reference_handle(fixture: &mut Fixture) -> ReferenceId {
    let owner = fixture.insert_reference();
    let reference_id = ReferenceId::new(owner.reference_id).unwrap();
    fixture
        .world
        .get_component_mut::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .try_install_gc_handle(reference_id, GCHandle(0xfeed))
        .unwrap();
    reference_id
}

fn install_retirement_capture(fixture: &mut Fixture) -> ReferenceId {
    let reference_id = install_reference_handle(fixture);
    fixture
        .world
        .remove_resource::<ActiveManagedDispatchSerial>();
    fixture.world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(capture_retirement_dispatch),
    });
    fixture
        .world
        .insert_resource(ManagedDispatchState::default());
    RETIREMENT_DISPATCH_EPOCH.with(|epoch| epoch.set(0));
    reference_id
}

fn assert_retirement_epoch_advanced(fixture: &Fixture, before: u64) {
    let after = fixture.world.resource::<ScriptStorageEpoch>().get();
    assert!(after > before);
    RETIREMENT_DISPATCH_EPOCH.with(|epoch| assert_eq!(epoch.get(), after));
}

#[test]
fn deferred_collection_without_dispatcher_preserves_handles_and_epoch() {
    let mut fixture = Fixture::new(false);
    let reference_id = install_reference_handle(&mut fixture);
    let before = fixture.world.resource::<ScriptStorageEpoch>().get();

    let error = crate::ffi::script::collect_deferred_script_references_from_world(
        &mut fixture.world,
        fixture.entity,
    )
    .unwrap_err();

    assert!(error.contains("no managed collection callback"));
    assert_eq!(fixture.world.resource::<ScriptStorageEpoch>().get(), before);
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(reference_id)
            .unwrap()
            .gc_handle(),
        GCHandle(0xfeed)
    );
}

#[test]
fn global_drain_without_dispatcher_preserves_handles_and_epoch() {
    let mut fixture = Fixture::new(false);
    let reference_id = install_reference_handle(&mut fixture);
    let before = fixture.world.resource::<ScriptStorageEpoch>().get();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        acacia_scripting_core::script_teardown::drain_all_reference_handles(&mut fixture.world)
    }));

    assert!(result.is_err());
    assert_eq!(fixture.world.resource::<ScriptStorageEpoch>().get(), before);
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(reference_id)
            .unwrap()
            .gc_handle(),
        GCHandle(0xfeed)
    );
}

#[test]
fn deferred_collection_advances_epoch_before_sweep_and_retirement_dispatch() {
    let mut fixture = Fixture::new(false);
    let reference_id = install_retirement_capture(&mut fixture);
    let before = fixture.world.resource::<ScriptStorageEpoch>().get();

    assert_eq!(
        crate::ffi::script::collect_deferred_script_references_from_world(
            &mut fixture.world,
            fixture.entity,
        )
        .unwrap(),
        1
    );

    assert_retirement_epoch_advanced(&fixture, before);
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .get(reference_id)
        .is_none());
}

#[test]
fn global_reference_drain_advances_epoch_before_retirement_dispatch() {
    let mut fixture = Fixture::new(false);
    let reference_id = install_retirement_capture(&mut fixture);
    let before = fixture.world.resource::<ScriptStorageEpoch>().get();

    assert_eq!(
        acacia_scripting_core::script_teardown::drain_all_reference_handles(&mut fixture.world)
            .unwrap(),
        1
    );

    assert_retirement_epoch_advanced(&fixture, before);
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(reference_id)
            .unwrap()
            .gc_handle(),
        GCHandle(0)
    );
}

#[test]
fn entity_reference_teardown_advances_epoch_before_retirement_dispatch() {
    let mut fixture = Fixture::new(false);
    install_retirement_capture(&mut fixture);
    let before = fixture.world.resource::<ScriptStorageEpoch>().get();

    acacia_scripting_core::script_teardown::fire_entity_reference_teardown(
        &mut fixture.world,
        fixture.entity,
    )
    .unwrap();

    assert_retirement_epoch_advanced(&fixture, before);
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());
}

#[test]
fn absent_table_transactions_lock_the_entity_across_script_types() {
    let mut fixture = Fixture::new(true);
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let first = exchange(prepare_packet(fixture.owner_a, 1, 1, 512));
    assert_eq!(first.header().status, PacketStatus::Ok);
    assert_ne!(first.header().transaction_id, 0);
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());

    let second = exchange(prepare_packet(fixture.owner_b.unwrap(), 1, 2, 512));
    assert_eq!(second.header().status, PacketStatus::TransactionState);
    assert_eq!(second.header().transaction_id, 0);

    let aborted = exchange(transaction_header(
        Opcode::Abort,
        3,
        first.header().transaction_id,
        64,
    ));
    assert_eq!(aborted.header().status, PacketStatus::Ok);
    let retry = exchange(prepare_packet(fixture.owner_b.unwrap(), 1, 4, 512));
    assert_eq!(retry.header().status, PacketStatus::Ok);
}

#[test]
fn canonical_no_table_transaction_retries_fetch_and_commits_atomically() {
    let mut fixture = Fixture::new(false);
    let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let initial_fixed = fixture.fixed_a();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let prepare = exchange(prepare_packet(fixture.owner_a, 1, 10, 512));
    assert_eq!(prepare.header().status, PacketStatus::Ok);
    assert_eq!(prepare.header().used_bytes, 112);
    assert_eq!(prepare.header().payload_offset, 0);
    let transaction_id = prepare.header().transaction_id;
    let receipt = prepare
        .records::<PrepareReceipt>(64, 1, "prepare receipt")
        .unwrap()[0];
    assert_eq!(receipt.adoption_count, 0);
    assert_eq!(receipt.retirement_count, 0);
    assert_eq!(receipt.fetch_prepared_required_bytes, 96);
    assert_eq!(receipt.expiry_dispatch_serial, DISPATCH_SERIAL);
    assert_eq!(fixture.fixed_a(), initial_fixed);
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());

    let too_small = exchange(transaction_header(
        Opcode::FetchPrepared,
        11,
        transaction_id,
        64,
    ));
    assert_eq!(too_small.header().status, PacketStatus::BufferTooSmall);
    assert_eq!(too_small.header().used_bytes, 64);
    assert_eq!(too_small.header().required_bytes, 96);
    assert_eq!(
        fixture
            .world
            .resource::<PreparedTransactionRegistry>()
            .get(transaction_id)
            .unwrap()
            .transaction
            .state(),
        PreparedTransactionState::Prepared
    );

    let fetched = exchange(transaction_header(
        Opcode::FetchPrepared,
        12,
        transaction_id,
        receipt.fetch_prepared_required_bytes as usize,
    ));
    assert_eq!(fetched.header().status, PacketStatus::Ok);
    assert_eq!(fetched.header().used_bytes, 96);
    assert_eq!(fetched.header().payload_offset, 0);
    assert_eq!(fetched.header().payload_length, 0);
    let plan = fetched
        .records::<PreparedPlanHeader>(64, 1, "prepared plan")
        .unwrap()[0];
    assert_eq!(plan.plan_digest, receipt.plan_digest);
    assert_eq!(plan.adoption_count, 0);
    assert_eq!(plan.retirement_count, 0);
    assert_eq!(
        fixture
            .world
            .resource::<PreparedTransactionRegistry>()
            .get(transaction_id)
            .unwrap()
            .transaction
            .state(),
        PreparedTransactionState::Fetched
    );

    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .unwrap()
        .transaction
        .retirement_digest();
    let committed = exchange(commit_packet(
        receipt.plan_digest,
        Digest128 {
            low: retirement_digest.low(),
            high: retirement_digest.high(),
        },
        transaction_id,
        13,
        0,
        &[],
    ));
    assert_eq!(committed.header().status, PacketStatus::Ok);
    assert_eq!(committed.header().used_bytes, 112);
    let commit = committed
        .records::<CommitReceipt>(64, 1, "commit receipt")
        .unwrap()[0];
    assert_eq!(commit.owner_revision, 1);
    assert_eq!(commit.fixed_revision, 1);
    assert_eq!(commit.graph_revision, 1);
    assert_eq!(commit.table_owner_id, 0);
    assert_eq!(commit.adopted_count, 0);
    assert_eq!(commit.retired_count, 0);
    assert_eq!(committed.header().storage_epoch, initial_epoch);
    assert_eq!(fixture.fixed_a(), initial_fixed);
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());
}

#[test]
fn active_reference_transaction_blocks_non_reference_patches_until_abort() {
    let mut fixture = Fixture::new(false);
    let reference_owner = fixture.insert_reference();
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    let graph_revision = table.graph_revision();
    let table_owner_id = table.owner().get();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let prepared = exchange(prepare_patch_packet(
        fixture.owner_a,
        1,
        graph_revision,
        table_owner_id,
        2,
        1,
        0u64.to_le_bytes().to_vec(),
        14,
        512,
    ));
    assert_eq!(prepared.header().status, PacketStatus::Ok);
    let transaction_id = prepared.header().transaction_id;
    let storage_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();

    let script_patch = exchange(patch_packet(
        fixture.owner_a,
        1,
        3,
        1,
        &[1, 0, 0, 0, b'x'],
        15,
    ));
    assert_eq!(script_patch.header().status, PacketStatus::TransactionState);
    assert!(fixture.dynamic_a().is_none());
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        storage_epoch
    );

    let reference_patch = exchange(patch_packet(
        reference_owner,
        1,
        1,
        1,
        &42i32.to_le_bytes(),
        16,
    ));
    assert_eq!(
        reference_patch.header().status,
        PacketStatus::TransactionState
    );
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(ReferenceId::new(reference_owner.reference_id).unwrap())
            .unwrap()
            .fixed(),
        &[0; 16]
    );
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        storage_epoch
    );

    let aborted = exchange(transaction_header(Opcode::Abort, 17, transaction_id, 64));
    assert_eq!(aborted.header().status, PacketStatus::Ok);

    let retry = exchange(patch_packet(
        fixture.owner_a,
        1,
        3,
        1,
        &[1, 0, 0, 0, b'x'],
        18,
    ));
    assert_eq!(retry.header().status, PacketStatus::Ok);
}

#[test]
fn commit_rejects_a_replaced_managed_attachment_with_unchanged_payload() {
    let mut fixture = Fixture::new(false);
    let initial_fixed = fixture.fixed_a();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let prepare = exchange(prepare_packet(fixture.owner_a, 1, 14, 512));
    assert_eq!(prepare.header().status, PacketStatus::Ok);
    let transaction_id = prepare.header().transaction_id;
    let receipt = prepare
        .records::<PrepareReceipt>(64, 1, "prepare receipt")
        .unwrap()[0];
    let fetched = exchange(transaction_header(
        Opcode::FetchPrepared,
        15,
        transaction_id,
        receipt.fetch_prepared_required_bytes as usize,
    ));
    assert_eq!(fetched.header().status, PacketStatus::Ok);

    let original_attachment = fixture
        .world
        .resource::<ManagedScriptStore>()
        .get(fixture.entity, ScriptTypeId(TYPE_A))
        .unwrap()
        .attachment_identity();
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .neutralize(fixture.entity, ScriptTypeId(TYPE_A))
        .unwrap();
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .adopt_neutralized(
            fixture.entity,
            ScriptTypeId(TYPE_A),
            ScriptSlot::new(
                GCHandle(99),
                FfiEntity::from(fixture.entity).0,
                CallbackMask::NONE,
            ),
            8,
        )
        .unwrap();
    let replacement = fixture
        .world
        .resource::<ManagedScriptStore>()
        .get(fixture.entity, ScriptTypeId(TYPE_A))
        .unwrap();
    assert_ne!(replacement.attachment_identity(), original_attachment);
    assert_eq!(replacement.fixed_fields(), initial_fixed);

    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .unwrap()
        .transaction
        .retirement_digest();
    let rejected = exchange(commit_packet(
        receipt.plan_digest,
        Digest128 {
            low: retirement_digest.low(),
            high: retirement_digest.high(),
        },
        transaction_id,
        16,
        0,
        &[],
    ));
    assert_eq!(rejected.header().status, PacketStatus::RevisionConflict);
    assert_eq!(fixture.fixed_a(), initial_fixed);
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .get(fixture.entity, ScriptTypeId(TYPE_A))
            .unwrap()
            .slot()
            .gc_handle,
        99
    );
    assert!(fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .is_ok());
}

#[test]
fn commit_rejects_sibling_attachment_topology_changes_after_prepare() {
    let mut fixture = Fixture::new(true);
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .neutralize(fixture.entity, ScriptTypeId(TYPE_B))
        .unwrap();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let prepare = exchange(prepare_packet(fixture.owner_a, 1, 17, 512));
    assert_eq!(prepare.header().status, PacketStatus::Ok);
    let transaction_id = prepare.header().transaction_id;
    let receipt = prepare
        .records::<PrepareReceipt>(64, 1, "prepare receipt")
        .unwrap()[0];
    let fetched = exchange(transaction_header(
        Opcode::FetchPrepared,
        18,
        transaction_id,
        receipt.fetch_prepared_required_bytes as usize,
    ));
    assert_eq!(fetched.header().status, PacketStatus::Ok);

    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .adopt_neutralized(
            fixture.entity,
            ScriptTypeId(TYPE_B),
            ScriptSlot::new(
                GCHandle(22),
                FfiEntity::from(fixture.entity).0,
                CallbackMask::NONE,
            ),
            8,
        )
        .unwrap();

    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .unwrap()
        .transaction
        .retirement_digest();
    let rejected = exchange(commit_packet(
        receipt.plan_digest,
        Digest128 {
            low: retirement_digest.low(),
            high: retirement_digest.high(),
        },
        transaction_id,
        19,
        0,
        &[],
    ));
    assert_eq!(rejected.header().status, PacketStatus::RevisionConflict);
    assert!(fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .is_ok());
}

#[test]
fn prepare_preserves_reference_entries_while_a_sibling_script_is_pending() {
    let mut fixture = Fixture::new(true);
    let retained = fixture.insert_reference();
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .remove(fixture.entity, ScriptTypeId(TYPE_B))
        .unwrap();
    PendingScriptFields::register(&mut fixture.world);
    let mut pending = PendingScriptFields::default();
    pending.insert_existing_native("Packet.TestB".to_owned());
    fixture.world.add_component(fixture.entity, pending);

    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .get();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let prepared = exchange(prepare_adoption_packet(
        fixture.owner_a,
        1,
        graph_revision,
        1,
        reference_layout,
        20,
    ));
    assert_eq!(prepared.header().status, PacketStatus::Ok);
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "pending sibling receipt")
        .unwrap()[0];
    assert_eq!(receipt.retirement_count, 0);
    let staged = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .unwrap()
        .transaction
        .staged_table();
    assert!(staged
        .get(ReferenceId::new(retained.reference_id).unwrap())
        .is_some());

    let aborted = exchange(transaction_header(Opcode::Abort, 21, transaction_id, 64));
    assert_eq!(aborted.header().status, PacketStatus::Ok);
}

#[test]
fn prepare_preserves_roots_from_a_neutral_managed_script_entry() {
    let mut fixture = Fixture::new(true);
    let retained = fixture.insert_reference();
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .get_mut(fixture.entity, ScriptTypeId(TYPE_B))
        .unwrap()
        .fixed_fields_mut()
        .copy_from_slice(&retained.reference_id.to_le_bytes());
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .neutralize(fixture.entity, ScriptTypeId(TYPE_B))
        .unwrap();

    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .get();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let prepared = exchange(prepare_adoption_packet(
        fixture.owner_a,
        1,
        graph_revision,
        1,
        reference_layout,
        22,
    ));
    assert_eq!(prepared.header().status, PacketStatus::Ok);
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "neutral sibling receipt")
        .unwrap()[0];
    assert_eq!(receipt.retirement_count, 0);
    let staged = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .unwrap()
        .transaction
        .staged_table();
    assert!(staged
        .get(ReferenceId::new(retained.reference_id).unwrap())
        .is_some());

    let aborted = exchange(transaction_header(Opcode::Abort, 23, transaction_id, 64));
    assert_eq!(aborted.header().status, PacketStatus::Ok);
}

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
        assert!(fixture
            .world
            .get_resource::<ActiveManagedDispatchSerial>()
            .is_none());
        let reference_id = u64::from_le_bytes(fixture.fixed_a().try_into().unwrap());
        assert_ne!(reference_id, 0);
        let table = fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap();
        assert!(table
            .get(acacia_scripting_core::ReferenceId::new(reference_id).unwrap())
            .is_some());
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
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());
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
        assert!(fixture
            .world
            .get_component::<ScriptReferenceTable>(entity_from_bits(owner.entity_bits))
            .is_none());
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

#[test]
fn adoption_reference_mutation_and_retirement_commit_only_at_commit() {
    let mut fixture = Fixture::new(false);
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .get();
    let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let prepared = exchange(prepare_adoption_packet(
        fixture.owner_a,
        1,
        1,
        1,
        reference_layout,
        400,
    ));
    assert_eq!(
        prepared.header().status,
        PacketStatus::Ok,
        "{}",
        response_detail(&prepared)
    );
    let adoption_transaction = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "adoption prepare receipt")
        .unwrap()[0];
    assert_eq!(receipt.adoption_count, 1);
    assert_eq!(receipt.retirement_count, 0);
    assert_eq!(fixture.fixed_a(), vec![0; 8]);
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        initial_epoch
    );

    let fetched = exchange(transaction_header(
        Opcode::FetchPrepared,
        401,
        adoption_transaction,
        receipt.fetch_prepared_required_bytes as usize,
    ));
    assert_eq!(fetched.header().status, PacketStatus::Ok);
    let plan = fetched
        .records::<PreparedPlanHeader>(64, 1, "adoption prepared plan")
        .unwrap()[0];
    assert_eq!(plan.adoption_count, 1);
    assert_eq!(plan.retirement_count, 0);
    assert_eq!(plan.adoptions_offset, 96);
    assert_eq!(fetched.header().payload_offset, 96);
    let adoption = fetched
        .records::<AdoptionIdentity>(
            plan.adoptions_offset,
            plan.adoption_count,
            "adoption identities",
        )
        .unwrap()[0];
    assert_eq!(adoption.local_reference_id, 1);
    assert_eq!(adoption.concrete_type_id, REFERENCE_TYPE);
    assert_eq!(adoption.layout_id, reference_layout);
    assert_ne!(adoption.table_owner_id, 0);
    assert_ne!(adoption.final_reference_id, 0);
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());

    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(adoption_transaction)
        .unwrap()
        .transaction
        .retirement_digest();
    let candidate_handle = 0xabc0_u64;
    let handle = CommitHandleRecord {
        local_reference_id: adoption.local_reference_id,
        flags: 0,
        gc_handle: candidate_handle,
        table_owner_id: adoption.table_owner_id,
        final_reference_id: adoption.final_reference_id,
        concrete_type_id: adoption.concrete_type_id,
        layout_id: adoption.layout_id,
    };
    let committed = exchange(commit_packet(
        receipt.plan_digest,
        Digest128 {
            low: retirement_digest.low(),
            high: retirement_digest.high(),
        },
        adoption_transaction,
        402,
        0,
        &[handle],
    ));
    assert_eq!(committed.header().status, PacketStatus::Ok);
    let commit = committed
        .records::<CommitReceipt>(64, 1, "adoption commit receipt")
        .unwrap()[0];
    assert_eq!(commit.owner_revision, 2);
    assert_eq!(commit.fixed_revision, 2);
    assert_eq!(commit.table_owner_id, adoption.table_owner_id);
    assert_eq!(commit.adopted_count, 1);
    assert_eq!(commit.retired_count, 0);
    assert_eq!(
        u64::from_le_bytes(fixture.fixed_a().try_into().unwrap()),
        adoption.final_reference_id
    );
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert_eq!(table.owner().get(), adoption.table_owner_id);
    assert_eq!(
        table
            .get(acacia_scripting_core::ReferenceId::new(adoption.final_reference_id).unwrap())
            .unwrap()
            .gc_handle()
            .0,
        candidate_handle
    );
    let adoption_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    assert!(adoption_epoch > initial_epoch);

    let reference_owner = OwnerKey::reference(
        fixture.owner_a.entity_bits,
        REFERENCE_TYPE,
        reference_layout,
        adoption.table_owner_id,
        adoption.final_reference_id,
    )
    .unwrap();
    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let external_self = (1u64 << 63) | adoption.final_reference_id;
    let reference_prepare = exchange(prepare_patch_packet(
        reference_owner,
        1,
        graph_revision,
        adoption.table_owner_id,
        2,
        1,
        external_self.to_le_bytes().to_vec(),
        403,
        512,
    ));
    assert_eq!(reference_prepare.header().status, PacketStatus::Ok);
    let reference_transaction = reference_prepare.header().transaction_id;
    let reference_receipt = reference_prepare
        .records::<PrepareReceipt>(64, 1, "reference prepare receipt")
        .unwrap()[0];
    assert_eq!(reference_receipt.adoption_count, 0);
    assert_eq!(reference_receipt.retirement_count, 0);
    let source_before = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .get(acacia_scripting_core::ReferenceId::new(adoption.final_reference_id).unwrap())
        .unwrap()
        .fixed()
        .to_vec();
    assert_eq!(&source_before[8..16], &[0; 8]);
    let reference_plan = exchange(transaction_header(
        Opcode::FetchPrepared,
        404,
        reference_transaction,
        reference_receipt.fetch_prepared_required_bytes as usize,
    ));
    assert_eq!(reference_plan.header().status, PacketStatus::Ok);
    let reference_retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(reference_transaction)
        .unwrap()
        .transaction
        .retirement_digest();
    let reference_commit = exchange(commit_packet(
        reference_receipt.plan_digest,
        Digest128 {
            low: reference_retirement_digest.low(),
            high: reference_retirement_digest.high(),
        },
        reference_transaction,
        405,
        0,
        &[],
    ));
    assert_eq!(reference_commit.header().status, PacketStatus::Ok);
    let reference_commit = reference_commit
        .records::<CommitReceipt>(64, 1, "reference commit receipt")
        .unwrap()[0];
    assert_eq!(reference_commit.owner_revision, 2);
    assert_eq!(reference_commit.fixed_revision, 2);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    let source = table
        .get(acacia_scripting_core::ReferenceId::new(adoption.final_reference_id).unwrap())
        .unwrap();
    assert_eq!(
        u64::from_le_bytes(source.fixed()[8..16].try_into().unwrap()),
        adoption.final_reference_id
    );
    let reference_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    assert!(reference_epoch > adoption_epoch);

    let retirement_graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let retirement_prepare = exchange(prepare_patch_packet(
        fixture.owner_a,
        2,
        retirement_graph_revision,
        0,
        1,
        2,
        0u64.to_le_bytes().to_vec(),
        406,
        512,
    ));
    assert_eq!(retirement_prepare.header().status, PacketStatus::Ok);
    let retirement_transaction = retirement_prepare.header().transaction_id;
    let retirement_receipt = retirement_prepare
        .records::<PrepareReceipt>(64, 1, "retirement prepare receipt")
        .unwrap()[0];
    assert_eq!(retirement_receipt.adoption_count, 0);
    assert_eq!(retirement_receipt.retirement_count, 1);
    assert_eq!(
        u64::from_le_bytes(fixture.fixed_a().try_into().unwrap()),
        adoption.final_reference_id
    );
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .get(acacia_scripting_core::ReferenceId::new(adoption.final_reference_id).unwrap())
        .is_some());

    let retirement_plan = exchange(transaction_header(
        Opcode::FetchPrepared,
        407,
        retirement_transaction,
        retirement_receipt.fetch_prepared_required_bytes as usize,
    ));
    assert_eq!(retirement_plan.header().status, PacketStatus::Ok);
    let plan = retirement_plan
        .records::<PreparedPlanHeader>(64, 1, "retirement prepared plan")
        .unwrap()[0];
    assert_eq!(plan.retirement_count, 1);
    assert_eq!(plan.retirements_offset, 96);
    let retirement = retirement_plan
        .records::<RetirementIdentity>(
            plan.retirements_offset,
            plan.retirement_count,
            "retirement identities",
        )
        .unwrap()[0];
    assert_eq!(retirement.table_owner_id, adoption.table_owner_id);
    assert_eq!(retirement.reference_id, adoption.final_reference_id);
    assert_eq!(retirement.gc_handle, candidate_handle);
    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(retirement_transaction)
        .unwrap()
        .transaction
        .retirement_digest();
    let retirement_commit = exchange(commit_packet(
        retirement_receipt.plan_digest,
        Digest128 {
            low: retirement_digest.low(),
            high: retirement_digest.high(),
        },
        retirement_transaction,
        408,
        1,
        &[],
    ));
    assert_eq!(retirement_commit.header().status, PacketStatus::Ok);
    let retirement_commit = retirement_commit
        .records::<CommitReceipt>(64, 1, "retirement commit receipt")
        .unwrap()[0];
    assert_eq!(retirement_commit.owner_revision, 3);
    assert_eq!(retirement_commit.fixed_revision, 3);
    assert_eq!(retirement_commit.adopted_count, 0);
    assert_eq!(retirement_commit.retired_count, 1);
    assert_eq!(fixture.fixed_a(), vec![0; 8]);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert!(table.is_empty());
    assert_eq!(table.owner().get(), adoption.table_owner_id);
    assert!(fixture.world.resource::<ScriptStorageEpoch>().get() > reference_epoch);
}

#[test]
fn rejected_commit_is_abortable_and_preserves_world_handles_revisions_and_epoch() {
    let mut fixture = Fixture::new(false);
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .get();
    let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let initial_fixed = fixture.fixed_a();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let prepared = exchange(prepare_adoption_packet(
        fixture.owner_a,
        1,
        1,
        1,
        reference_layout,
        450,
    ));
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "rejected prepare receipt")
        .unwrap()[0];
    let fetched = exchange(transaction_header(
        Opcode::FetchPrepared,
        451,
        transaction_id,
        receipt.fetch_prepared_required_bytes as usize,
    ));
    let plan = fetched
        .records::<PreparedPlanHeader>(64, 1, "rejected prepared plan")
        .unwrap()[0];
    let adoption = fetched
        .records::<AdoptionIdentity>(
            plan.adoptions_offset,
            plan.adoption_count,
            "rejected adoption identity",
        )
        .unwrap()[0];
    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .unwrap()
        .transaction
        .retirement_digest();
    let rejected = exchange(commit_packet(
        receipt.plan_digest,
        Digest128 {
            low: retirement_digest.low(),
            high: retirement_digest.high(),
        },
        transaction_id,
        452,
        0,
        &[CommitHandleRecord {
            local_reference_id: adoption.local_reference_id,
            flags: 0,
            gc_handle: 0xbeef,
            table_owner_id: adoption.table_owner_id,
            final_reference_id: adoption.final_reference_id,
            concrete_type_id: adoption.concrete_type_id,
            layout_id: adoption.layout_id + 1,
        }],
    ));
    assert_eq!(rejected.header().status, PacketStatus::HandleRejected);
    assert_eq!(
        fixture
            .world
            .resource::<PreparedTransactionRegistry>()
            .get(transaction_id)
            .unwrap()
            .transaction
            .state(),
        PreparedTransactionState::Fetched
    );
    assert_eq!(fixture.fixed_a(), initial_fixed);
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        initial_epoch
    );
    let aborted = exchange(transaction_header(Opcode::Abort, 453, transaction_id, 64));
    assert_eq!(aborted.header().status, PacketStatus::Ok);
}

#[test]
fn created_table_commit_writes_fixed_and_dynamic_sources_before_archetype_move() {
    let mut fixture = Fixture::new(false);
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .get();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let prepared = exchange(prepare_fixed_and_dynamic_adoption_packet(
        fixture.owner_a,
        reference_layout,
        470,
    ));
    assert_eq!(
        prepared.header().status,
        PacketStatus::Ok,
        "{}",
        response_detail(&prepared)
    );
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "fixed/dynamic prepare receipt")
        .unwrap()[0];
    assert_eq!(fixture.fixed_a(), vec![0; 8]);
    assert_eq!(fixture.dynamic_a(), None);
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .is_none());

    let fetched = exchange(transaction_header(
        Opcode::FetchPrepared,
        471,
        transaction_id,
        receipt.fetch_prepared_required_bytes as usize,
    ));
    let plan = fetched
        .records::<PreparedPlanHeader>(64, 1, "fixed/dynamic prepared plan")
        .unwrap()[0];
    let adoption = fetched
        .records::<AdoptionIdentity>(
            plan.adoptions_offset,
            plan.adoption_count,
            "fixed/dynamic adoption",
        )
        .unwrap()[0];
    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .unwrap()
        .transaction
        .retirement_digest();
    let committed = exchange(commit_packet(
        receipt.plan_digest,
        Digest128 {
            low: retirement_digest.low(),
            high: retirement_digest.high(),
        },
        transaction_id,
        472,
        0,
        &[CommitHandleRecord {
            local_reference_id: adoption.local_reference_id,
            flags: 0,
            gc_handle: 0xcafe,
            table_owner_id: adoption.table_owner_id,
            final_reference_id: adoption.final_reference_id,
            concrete_type_id: adoption.concrete_type_id,
            layout_id: adoption.layout_id,
        }],
    ));
    assert_eq!(committed.header().status, PacketStatus::Ok);
    let expected = adoption.final_reference_id.to_le_bytes().to_vec();
    assert_eq!(fixture.fixed_a(), expected);
    assert_eq!(fixture.dynamic_a(), Some(expected));
    assert!(fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .get(acacia_scripting_core::ReferenceId::new(adoption.final_reference_id).unwrap())
        .is_some());
}

#[test]
fn commit_preserves_sibling_dynamic_writes_after_prepare() {
    let mut fixture = Fixture::new(true);
    let encode_string = |value: &str| {
        let mut encoded = (value.len() as i32).to_le_bytes().to_vec();
        encoded.extend_from_slice(value.as_bytes());
        encoded
    };
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .dynamic_fields_mut(fixture.entity)
        .unwrap()
        .set(
            TYPE_B,
            "Label".to_owned(),
            DynamicFieldValue::binary(encode_string("before")),
        );
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .get();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let prepared = exchange(prepare_fixed_and_dynamic_adoption_packet(
        fixture.owner_a,
        reference_layout,
        473,
    ));
    assert_eq!(prepared.header().status, PacketStatus::Ok);
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "sibling prepare receipt")
        .unwrap()[0];
    let fetched = exchange(transaction_header(
        Opcode::FetchPrepared,
        474,
        transaction_id,
        receipt.fetch_prepared_required_bytes as usize,
    ));
    assert_eq!(fetched.header().status, PacketStatus::Ok);
    let plan = fetched
        .records::<PreparedPlanHeader>(64, 1, "sibling prepared plan")
        .unwrap()[0];
    let adoption = fetched
        .records::<AdoptionIdentity>(
            plan.adoptions_offset,
            plan.adoption_count,
            "sibling adoption",
        )
        .unwrap()[0];

    let sibling_write = encode_string("after");
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .dynamic_fields_mut(fixture.entity)
        .unwrap()
        .set(
            TYPE_B,
            "Label".to_owned(),
            DynamicFieldValue::binary(sibling_write.clone()),
        );

    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .unwrap()
        .transaction
        .retirement_digest();
    let committed = exchange(commit_packet(
        receipt.plan_digest,
        Digest128 {
            low: retirement_digest.low(),
            high: retirement_digest.high(),
        },
        transaction_id,
        475,
        0,
        &[CommitHandleRecord {
            local_reference_id: adoption.local_reference_id,
            flags: 0,
            gc_handle: 0xcaff,
            table_owner_id: adoption.table_owner_id,
            final_reference_id: adoption.final_reference_id,
            concrete_type_id: adoption.concrete_type_id,
            layout_id: adoption.layout_id,
        }],
    ));
    assert_eq!(committed.header().status, PacketStatus::Ok);
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(fixture.entity)
            .unwrap()
            .get(TYPE_B, "Label")
            .unwrap()
            .bytes,
        sibling_write
    );
}

#[test]
fn fetch_script_and_reference_responses_have_exact_canonical_tails() {
    let mut fixture = Fixture::new(false);
    let reference_owner = fixture.insert_reference();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let flags =
        FETCH_FLAG_FIXED_BLOB | FETCH_FLAG_ALL_DYNAMIC_FIELDS | FETCH_FLAG_RESOLVE_REFERENCES;
    let too_small = exchange(fetch_packet(fixture.owner_a, 0, flags, &[], 499, 128));
    assert_eq!(too_small.header().status, PacketStatus::BufferTooSmall);
    assert_eq!(too_small.header().used_bytes, 64);
    assert_eq!(too_small.header().required_bytes, 380);
    let script = exchange(fetch_packet(fixture.owner_a, 0, flags, &[], 500, 1024));
    assert_eq!(script.header().status, PacketStatus::Ok);
    assert_eq!(script.header().used_bytes, 380);
    let snapshot = script
        .records::<OwnerSnapshot>(64, 1, "script owner snapshot")
        .unwrap()[0];
    assert_eq!(snapshot.dynamic_records_offset, 168);
    assert_eq!(snapshot.dynamic_record_count, 2);
    assert_eq!(snapshot.resolved_references_offset, 216);
    assert_eq!(snapshot.resolved_reference_count, 2);
    assert_eq!((snapshot.fixed_offset, snapshot.fixed_length), (344, 8));
    assert_eq!(
        (
            snapshot.canonical_name_offset,
            snapshot.canonical_name_length
        ),
        (368, 12)
    );
    let dynamic = script
        .records::<DynamicFieldRecord>(
            snapshot.dynamic_records_offset,
            snapshot.dynamic_record_count,
            "script dynamic metadata",
        )
        .unwrap();
    assert_eq!(dynamic[0].field_id, 2);
    assert_eq!(dynamic[0].flags, DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES);
    assert_eq!((dynamic[0].data_offset, dynamic[0].data_length), (352, 8));
    assert_eq!(dynamic[1].field_id, 3);
    assert_eq!(dynamic[1].flags, DYNAMIC_FIELD_FLAG_IS_NULL);
    assert_eq!((dynamic[1].data_offset, dynamic[1].data_length), (360, 4));
    let resolved = script
        .records::<ResolvedReferenceRecord>(
            snapshot.resolved_references_offset,
            snapshot.resolved_reference_count,
            "script resolved references",
        )
        .unwrap();
    assert_eq!(resolved[0].field_id, 1);
    assert_eq!(resolved[0].role, ReferenceRole::Fixed);
    assert_eq!(resolved[1].field_id, 2);
    assert_eq!(resolved[1].role, ReferenceRole::DynamicValue);
    assert!(resolved
        .iter()
        .all(|record| record.flags == RESOLVED_REFERENCE_FLAG_NULL));
    assert_eq!(&script.bytes()[344..352], &[0; 8]);
    assert_eq!(&script.bytes()[352..360], &[0; 8]);
    assert_eq!(&script.bytes()[360..364], &(-1i32).to_le_bytes());
    assert_eq!(&script.bytes()[368..380], b"Packet.TestA");

    let metadata = exchange(fetch_packet(
        fixture.owner_a,
        0,
        flags | FETCH_FLAG_METADATA_ONLY,
        &[],
        501,
        1024,
    ));
    assert_eq!(metadata.header().used_bytes, 356);
    let metadata_snapshot = metadata
        .records::<OwnerSnapshot>(64, 1, "metadata-only owner snapshot")
        .unwrap()[0];
    assert_eq!(
        (
            metadata_snapshot.fixed_offset,
            metadata_snapshot.fixed_length
        ),
        (0, 0)
    );
    let metadata_dynamic = metadata
        .records::<DynamicFieldRecord>(
            metadata_snapshot.dynamic_records_offset,
            metadata_snapshot.dynamic_record_count,
            "metadata-only dynamic field",
        )
        .unwrap();
    assert!(metadata_dynamic
        .iter()
        .all(|field| (field.data_offset, field.data_length) == (0, 0)));
    assert_eq!(&metadata.bytes()[344..356], b"Packet.TestA");

    let unchanged = exchange(fetch_packet(
        fixture.owner_a,
        snapshot.owner_revision,
        FETCH_FLAG_FIXED_BLOB,
        &[],
        502,
        128,
    ));
    assert_eq!(unchanged.header().used_bytes, 64);
    assert_ne!(unchanged.header().flags & PACKET_FLAG_UNCHANGED, 0);

    let reference = exchange(fetch_packet(
        reference_owner,
        0,
        FETCH_FLAG_FIXED_BLOB | FETCH_FLAG_RESOLVE_REFERENCES,
        &[],
        503,
        512,
    ));
    assert_eq!(reference.header().status, PacketStatus::Ok);
    assert_eq!(reference.header().used_bytes, 264);
    let reference_snapshot = reference
        .records::<OwnerSnapshot>(64, 1, "reference owner snapshot")
        .unwrap()[0];
    assert_eq!(reference_snapshot.dynamic_record_count, 0);
    assert_eq!(
        (
            reference_snapshot.resolved_references_offset,
            reference_snapshot.resolved_reference_count
        ),
        (168, 1)
    );
    assert_eq!(
        (
            reference_snapshot.fixed_offset,
            reference_snapshot.fixed_length
        ),
        (232, 16)
    );
    assert_eq!(
        (
            reference_snapshot.canonical_name_offset,
            reference_snapshot.canonical_name_length
        ),
        (248, 16)
    );
    assert_eq!(&reference.bytes()[232..248], &[0; 16]);
    assert_eq!(&reference.bytes()[248..264], b"Packet.Reference");
}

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

    let failure = live_handles(&fixture.world).unwrap_err();
    assert_eq!(failure.status, PacketStatus::Internal);
}

#[test]
fn attach_rejects_a_gc_handle_owned_by_another_script_atomically() {
    let mut fixture = Fixture::new(false);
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
    assert!(fixture
        .world
        .resource::<ManagedScriptStore>()
        .get(target, ScriptTypeId(TYPE_A))
        .is_none());
    assert!(fixture
        .world
        .resource::<crate::systems::ScriptDispatchIndex>()
        .is_empty());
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
    assert!(fixture
        .world
        .resource::<ManagedScriptStore>()
        .get(target, ScriptTypeId(TYPE_A))
        .is_none());
    assert!(fixture
        .world
        .resource::<crate::systems::ScriptDispatchIndex>()
        .is_empty());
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

#[test]
fn stale_script_attachment_owner_is_rejected_by_fetch_patch_and_prepare() {
    let mut fixture = Fixture::new(false);
    let stale_owner = fixture.owner_a;
    let replacement_fixed = vec![0x5a; 8];
    let entity_bits = FfiEntity::from(fixture.entity).0;
    {
        let store = fixture.world.resource_mut::<ManagedScriptStore>();
        store.remove(fixture.entity, ScriptTypeId(TYPE_A)).unwrap();
        store
            .insert(
                fixture.entity,
                ScriptTypeId(TYPE_A),
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(0xbeef), entity_bits, CallbackMask::NONE),
                    replacement_fixed.clone(),
                ),
                8,
            )
            .unwrap();
    }
    let replacement_identity = fixture
        .world
        .resource::<ManagedScriptStore>()
        .get(fixture.entity, ScriptTypeId(TYPE_A))
        .unwrap()
        .attachment_identity();
    assert_ne!(replacement_identity, stale_owner.table_owner_id);

    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();
    let fetched = exchange(fetch_packet(
        stale_owner,
        0,
        FETCH_FLAG_METADATA_ONLY,
        &[],
        524,
        512,
    ));
    assert_eq!(fetched.header().status, PacketStatus::IdentityMismatch);

    let patched = exchange(patch_packet(stale_owner, 1, 1, 1, &[1, 0, 0, 0], 525));
    assert_eq!(patched.header().status, PacketStatus::IdentityMismatch);

    let prepared = exchange(prepare_packet(stale_owner, 1, 526, 512));
    assert_eq!(prepared.header().status, PacketStatus::IdentityMismatch);

    let replacement = fixture
        .world
        .resource::<ManagedScriptStore>()
        .get(fixture.entity, ScriptTypeId(TYPE_A))
        .unwrap();
    assert_eq!(replacement.attachment_identity(), replacement_identity);
    assert_eq!(replacement.fixed_fields(), replacement_fixed);
    assert_eq!(replacement.slot().gc_handle, 0xbeef);
}

#[test]
fn patch_script_and_reference_responses_are_exact_and_failures_are_atomic() {
    let mut fixture = Fixture::new(false);
    let reference_owner = fixture.insert_reference();
    let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let label = vec![1, 0, 0, 0, b'x'];
    let patched = exchange(patch_packet(fixture.owner_a, 1, 3, 1, &label, 540));
    assert_eq!(patched.header().status, PacketStatus::Ok);
    assert_eq!(patched.header().used_bytes, 160);
    let revision = patched
        .records::<OwnerRevisionRecord>(64, 1, "script patch revision")
        .unwrap()[0];
    assert_eq!(revision.owner_revision, 2);
    assert_eq!(revision.fixed_revision, 1);
    assert_eq!(
        (revision.patch_results_offset, revision.patch_result_count),
        (144, 1)
    );
    let result = patched
        .records::<PatchResult>(144, 1, "script patch result")
        .unwrap()[0];
    assert_eq!(result.field_id, 3);
    assert_eq!(result.field_revision, 2);
    let mut expected_result = [0; 16];
    result.encode(&mut expected_result).unwrap();
    assert_eq!(&patched.bytes()[144..160], &expected_result);
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(fixture.entity)
            .unwrap()
            .get(TYPE_A, "Label")
            .unwrap()
            .bytes,
        label
    );
    let changed_epoch = patched.header().storage_epoch;
    assert!(changed_epoch > initial_epoch);

    let no_op = exchange(patch_packet(fixture.owner_a, 2, 3, 2, &label, 541));
    let no_op_revision = no_op
        .records::<OwnerRevisionRecord>(64, 1, "no-op patch revision")
        .unwrap()[0];
    assert_eq!(no_op_revision.owner_revision, 2);
    assert_eq!(no_op.header().storage_epoch, changed_epoch);

    let stale = exchange(patch_packet(
        fixture.owner_a,
        1,
        3,
        2,
        &[1, 0, 0, 0, b'y'],
        542,
    ));
    assert_eq!(stale.header().status, PacketStatus::RevisionConflict);
    assert_ne!(stale.header().flags & PACKET_FLAG_FATAL, 0);
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(fixture.entity)
            .unwrap()
            .get(TYPE_A, "Label")
            .unwrap()
            .bytes,
        label
    );
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        changed_epoch
    );

    let rid_rejected = exchange(patch_packet(
        fixture.owner_a,
        2,
        2,
        1,
        &0u64.to_le_bytes(),
        543,
    ));
    assert_eq!(rid_rejected.header().status, PacketStatus::InvalidPacket);
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        changed_epoch
    );

    let reference_graph = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let reference_patch = exchange(patch_packet(
        reference_owner,
        1,
        1,
        1,
        &42i32.to_le_bytes(),
        544,
    ));
    assert_eq!(reference_patch.header().status, PacketStatus::Ok);
    assert_eq!(reference_patch.header().used_bytes, 160);
    let reference_revision = reference_patch
        .records::<OwnerRevisionRecord>(64, 1, "reference patch revision")
        .unwrap()[0];
    assert_eq!(reference_revision.owner_revision, 2);
    assert_eq!(reference_revision.fixed_revision, 2);
    assert_eq!(reference_revision.graph_revision, reference_graph);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    let entry = table
        .get(acacia_scripting_core::ReferenceId::new(reference_owner.reference_id).unwrap())
        .unwrap();
    assert_eq!(&entry.fixed()[..4], &42i32.to_le_bytes());

    let before_limit_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let before_limit_fixed = fixture.fixed_a();
    let before_limit_dynamic = fixture
        .world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(fixture.entity)
        .unwrap()
        .get(TYPE_A, "Label")
        .unwrap()
        .bytes
        .clone();
    let limited = exchange(patch_limit_packet(fixture.owner_a, 545));
    assert_eq!(limited.header().status, PacketStatus::LimitExceeded);
    assert_eq!(fixture.fixed_a(), before_limit_fixed);
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(fixture.entity)
            .unwrap()
            .get(TYPE_A, "Label")
            .unwrap()
            .bytes,
        before_limit_dynamic
    );
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        before_limit_epoch
    );
}

fn field_map_metadata(script_types: &[u64]) -> FieldMapMetadata {
    let scripts = script_types
        .iter()
        .map(|type_id| {
            acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                type_id: *type_id,
                layout_fingerprint: 0,
                type_aliases: Vec::new(),
                blob_size: 8,
                blob_alignment: 8,
                fields: vec![FieldEntry {
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 0,
                    name: "Target".to_owned(),
                    aliases: Vec::new(),
                }],
                dynamic_fields: vec![
                    DynamicFieldEntry {
                        kind: DynamicFieldKind::Scalar,
                        element_tag: 0,
                        key_tag: 0,
                        value_tag: FIELD_TAG_REFERENCE_RID,
                        name: "DynamicTarget".to_owned(),
                        aliases: Vec::new(),
                        element_layout: Vec::new(),
                        key_layout: Vec::new(),
                        value_layout: Vec::new(),
                    },
                    DynamicFieldEntry {
                        kind: DynamicFieldKind::Scalar,
                        element_tag: 0,
                        key_tag: 0,
                        value_tag: DYNAMIC_TAG_STRING,
                        name: "Label".to_owned(),
                        aliases: Vec::new(),
                        element_layout: Vec::new(),
                        key_layout: Vec::new(),
                        value_layout: Vec::new(),
                    },
                ],
                default_blob: vec![0; 8],
                dynamic_defaults: vec![
                    DynamicFieldDefault {
                        name: "DynamicTarget".to_owned(),
                        bytes: vec![0; 8],
                    },
                    DynamicFieldDefault {
                        name: "Label".to_owned(),
                        bytes: (-1i32).to_le_bytes().to_vec(),
                    },
                ],
            })
            .expect("seal canonical v7 field-map fixture")
        })
        .collect::<Vec<_>>();
    let mut bindings = script_types
        .iter()
        .map(|type_id| ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: *type_id,
            field_name: "Target".to_owned(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        })
        .collect::<Vec<_>>();
    bindings.push(ReferenceBinding {
        owner_kind: SerializedTypeOwnerKind::Reference,
        owner_type_id: REFERENCE_TYPE,
        field_name: "Child".to_owned(),
        role: ReferenceFieldRole::Fixed,
        contract_id: ReferenceContractId(0),
    });
    for type_id in script_types {
        bindings.push(ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: *type_id,
            field_name: "DynamicTarget".to_owned(),
            role: ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Value,
                aggregate_path: None,
            },
            contract_id: ReferenceContractId(0),
        });
    }
    acacia_scripting_core::field_map::seal_field_map_metadata_layout_fingerprints(
        FieldMapMetadata {
            script_types: scripts,
            reference_types: vec![ReferenceTypeEntry {
                full_name: "Packet.Reference".to_owned(),
                factory_eligible: true,
                field_blob: FieldBlobEntry {
                    type_id: REFERENCE_TYPE,
                    layout_fingerprint: 0,
                    type_aliases: Vec::new(),
                    blob_size: 16,
                    blob_alignment: 8,
                    fields: vec![
                        FieldEntry {
                            type_tag: DYNAMIC_TAG_I32,
                            ecs_offset: 0,
                            name: "Value".to_owned(),
                            aliases: Vec::new(),
                        },
                        FieldEntry {
                            type_tag: FIELD_TAG_REFERENCE_RID,
                            ecs_offset: 8,
                            name: "Child".to_owned(),
                            aliases: Vec::new(),
                        },
                    ],
                    dynamic_fields: Vec::new(),
                    default_blob: vec![0; 16],
                    dynamic_defaults: Vec::new(),
                },
            }],
            reference_contracts: vec![ReferenceContract {
                declared_type: "Packet.IReference".to_owned(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Packet.Reference".to_owned(),
                    type_id: REFERENCE_TYPE,
                }],
            }],
            reference_bindings: bindings,
        },
    )
    .expect("seal packet reference metadata")
}

fn fetch_packet(
    owner: OwnerKey,
    known_owner_revision: u64,
    flags: u16,
    field_ids: &[u32],
    request_id: u64,
    capacity: usize,
) -> Vec<u8> {
    let ids_offset = if field_ids.is_empty() { 0 } else { 128 };
    let used = 128 + field_ids.len() * 4;
    assert!(capacity >= used);
    let mut packet = vec![0; capacity];
    FetchQuery {
        owner,
        known_owner_revision,
        field_ids_offset: ids_offset,
        field_count: field_ids.len() as u16,
        flags,
    }
    .encode(&mut packet[64..128])
    .unwrap();
    for (index, field_id) in field_ids.iter().enumerate() {
        packet[128 + index * 4..132 + index * 4].copy_from_slice(&field_id.to_le_bytes());
    }
    let mut header = PacketHeader::request(Opcode::Fetch, request_id);
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    if !field_ids.is_empty() {
        header.payload_offset = 128;
        header.payload_length = (field_ids.len() * 4) as u32;
    }
    header.encode(&mut packet).unwrap();
    packet
}

fn install_packet(records: &[InstallHandleRecord], request_id: u64) -> Vec<u8> {
    let used = 64 + records.len() * InstallHandleRecord::SIZE;
    let mut packet = vec![0; used];
    for (index, record) in records.iter().enumerate() {
        let start = 64 + index * InstallHandleRecord::SIZE;
        record
            .encode(&mut packet[start..start + InstallHandleRecord::SIZE])
            .unwrap();
    }
    let mut header = PacketHeader::request(Opcode::InstallHandles, request_id);
    header.used_bytes = used as u32;
    header.record_count = records.len() as u32;
    header.records_offset = 64;
    header.encode(&mut packet).unwrap();
    packet
}

fn patch_packet(
    owner: OwnerKey,
    expected_owner_revision: u64,
    field_id: u32,
    expected_field_revision: u64,
    value: &[u8],
    request_id: u64,
) -> Vec<u8> {
    let used = 160 + value.len();
    let mut packet = vec![0; used];
    PatchOwnerRecord {
        owner,
        expected_owner_revision,
        patches_offset: 128,
        patch_count: 1,
    }
    .encode(&mut packet[64..128])
    .unwrap();
    NonReferencePatch {
        field_id,
        flags: 0,
        expected_field_revision,
        value_offset: 160,
        value_length: value.len() as u32,
    }
    .encode(&mut packet[128..160])
    .unwrap();
    packet[160..used].copy_from_slice(value);
    let mut header = PacketHeader::request(Opcode::PatchNonReference, request_id);
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    header.payload_offset = 128;
    header.payload_length = (used - 128) as u32;
    header.encode(&mut packet).unwrap();
    packet
}

fn patch_limit_packet(owner: OwnerKey, request_id: u64) -> Vec<u8> {
    let mut packet = vec![0; 128];
    PatchOwnerRecord {
        owner,
        expected_owner_revision: 2,
        patches_offset: 128,
        patch_count: 1,
    }
    .encode(&mut packet[64..128])
    .unwrap();
    packet[124..128].copy_from_slice(&4097u32.to_le_bytes());
    let mut header = PacketHeader::request(Opcode::PatchNonReference, request_id);
    header.used_bytes = 128;
    header.record_count = 1;
    header.records_offset = 64;
    header.encode(&mut packet).unwrap();
    packet
}

fn prepare_packet(
    owner: OwnerKey,
    expected_owner_revision: u64,
    request_id: u64,
    capacity: usize,
) -> Vec<u8> {
    prepare_patch_packet(
        owner,
        expected_owner_revision,
        1,
        0,
        1,
        1,
        0u64.to_le_bytes().to_vec(),
        request_id,
        capacity,
    )
}

#[allow(clippy::too_many_arguments)]
fn prepare_patch_packet(
    owner: OwnerKey,
    expected_owner_revision: u64,
    expected_graph_revision: u64,
    external_table_owner_id: u64,
    field_id: u32,
    field_revision: u64,
    replacement: Vec<u8>,
    request_id: u64,
    capacity: usize,
) -> Vec<u8> {
    let replacement_offset = 192usize;
    let used = replacement_offset + replacement.len();
    assert!(capacity >= used);
    let mut packet = vec![0; capacity];
    PrepareSourceRecord {
        owner,
        expected_owner_revision,
        expected_graph_revision,
        external_table_owner_id,
        patches_offset: 160,
        patch_count: 1,
        nodes_offset: 0,
        node_count: 0,
        node_fields_offset: 0,
        node_field_count: 0,
    }
    .encode(&mut packet[64..160])
    .unwrap();
    MutationPatch {
        field_id,
        flags: PATCH_FLAG_DETACHED_REFERENCE_IDS,
        expected_field_revision: field_revision,
        replacement_offset: replacement_offset as u32,
        replacement_length: replacement.len() as u32,
    }
    .encode(&mut packet[160..192])
    .unwrap();
    packet[replacement_offset..used].copy_from_slice(&replacement);
    let mut header = PacketHeader::request(Opcode::Prepare, request_id);
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    header.payload_offset = 160;
    header.payload_length = (used - 160) as u32;
    header.encode(&mut packet).unwrap();
    packet
}

fn prepare_adoption_packet(
    owner: OwnerKey,
    expected_owner_revision: u64,
    expected_graph_revision: u64,
    field_revision: u64,
    expected_reference_layout: u64,
    request_id: u64,
) -> Vec<u8> {
    let used = 256usize;
    let mut packet = vec![0; 512];
    PrepareSourceRecord {
        owner,
        expected_owner_revision,
        expected_graph_revision,
        external_table_owner_id: 0,
        patches_offset: 160,
        patch_count: 1,
        nodes_offset: 192,
        node_count: 1,
        node_fields_offset: 0,
        node_field_count: 0,
    }
    .encode(&mut packet[64..160])
    .unwrap();
    MutationPatch {
        field_id: 1,
        flags: PATCH_FLAG_DETACHED_REFERENCE_IDS,
        expected_field_revision: field_revision,
        replacement_offset: 232,
        replacement_length: 8,
    }
    .encode(&mut packet[160..192])
    .unwrap();
    AdoptionNode {
        local_reference_id: 1,
        dynamic_start: 0,
        concrete_type_id: REFERENCE_TYPE,
        expected_layout_id: expected_reference_layout,
        fixed_offset: 240,
        fixed_length: 16,
        dynamic_count: 0,
    }
    .encode(&mut packet[192..232])
    .unwrap();
    packet[232..240].copy_from_slice(&1u64.to_le_bytes());
    let mut header = PacketHeader::request(Opcode::Prepare, request_id);
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    header.payload_offset = 160;
    header.payload_length = 96;
    header.encode(&mut packet).unwrap();
    packet
}

fn prepare_fixed_and_dynamic_adoption_packet(
    owner: OwnerKey,
    expected_reference_layout: u64,
    request_id: u64,
) -> Vec<u8> {
    let used = 296usize;
    let mut packet = vec![0; 512];
    PrepareSourceRecord {
        owner,
        expected_owner_revision: 1,
        expected_graph_revision: 1,
        external_table_owner_id: 0,
        patches_offset: 160,
        patch_count: 2,
        nodes_offset: 224,
        node_count: 1,
        node_fields_offset: 0,
        node_field_count: 0,
    }
    .encode(&mut packet[64..160])
    .unwrap();
    for (index, field_id) in [1, 2].into_iter().enumerate() {
        MutationPatch {
            field_id,
            flags: PATCH_FLAG_DETACHED_REFERENCE_IDS,
            expected_field_revision: 1,
            replacement_offset: 264 + index as u32 * 8,
            replacement_length: 8,
        }
        .encode(&mut packet[160 + index * 32..192 + index * 32])
        .unwrap();
    }
    AdoptionNode {
        local_reference_id: 1,
        dynamic_start: 0,
        concrete_type_id: REFERENCE_TYPE,
        expected_layout_id: expected_reference_layout,
        fixed_offset: 280,
        fixed_length: 16,
        dynamic_count: 0,
    }
    .encode(&mut packet[224..264])
    .unwrap();
    packet[264..272].copy_from_slice(&1u64.to_le_bytes());
    packet[272..280].copy_from_slice(&1u64.to_le_bytes());
    let mut header = PacketHeader::request(Opcode::Prepare, request_id);
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    header.payload_offset = 160;
    header.payload_length = 136;
    header.encode(&mut packet).unwrap();
    packet
}

fn transaction_header(
    opcode: Opcode,
    request_id: u64,
    transaction_id: u64,
    capacity: usize,
) -> Vec<u8> {
    let mut packet = vec![0; capacity];
    let mut header = PacketHeader::request(opcode, request_id);
    header.transaction_id = transaction_id;
    header.encode(&mut packet).unwrap();
    packet
}

fn commit_packet(
    plan: Digest128,
    retirement: Digest128,
    transaction_id: u64,
    request_id: u64,
    validated_retirement_count: u32,
    handles: &[CommitHandleRecord],
) -> Vec<u8> {
    let handles_offset = if handles.is_empty() { 0 } else { 112 };
    let used = 112 + handles.len() * CommitHandleRecord::SIZE;
    let mut packet = vec![0; used];
    CommitBody {
        plan_digest: plan,
        retirement_ack_digest: retirement,
        handles_offset,
        handle_count: handles.len() as u32,
        validated_retirement_count,
        flags: 0,
    }
    .encode(&mut packet[64..112])
    .unwrap();
    for (index, handle) in handles.iter().enumerate() {
        let start = 112 + index * CommitHandleRecord::SIZE;
        handle
            .encode(&mut packet[start..start + CommitHandleRecord::SIZE])
            .unwrap();
    }
    let mut header = PacketHeader::request(Opcode::Commit, request_id);
    header.transaction_id = transaction_id;
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    if !handles.is_empty() {
        header.payload_offset = 112;
        header.payload_length = (used - 112) as u32;
    }
    header.encode(&mut packet).unwrap();
    packet
}

fn exchange(packet: Vec<u8>) -> PacketView<'static> {
    exchange_with_return(packet).1
}

fn exchange_with_return(mut packet: Vec<u8>) -> (u32, PacketView<'static>) {
    let returned = unsafe {
        acacia_script_exchange(packet.as_mut_ptr(), u32::try_from(packet.len()).unwrap())
    };
    let packet = Box::leak(packet.into_boxed_slice());
    let view = PacketView::decode_response(packet).unwrap();
    assert_eq!(returned, u32::from(view.header().status));
    (returned, view)
}

fn owner_bytes(owner: OwnerKey) -> [u8; 48] {
    let mut bytes = [0; 48];
    owner.encode(&mut bytes).unwrap();
    bytes
}

fn response_detail(view: &PacketView<'_>) -> String {
    let header = view.header();
    view.utf8(
        header.payload_offset,
        header.payload_length,
        "test response detail",
    )
    .unwrap_or("")
    .to_owned()
}
