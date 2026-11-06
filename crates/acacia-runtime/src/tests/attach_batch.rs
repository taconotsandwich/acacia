use super::*;

const ATTACH_BATCH_SCRIPT_A: &str = "Game.AttachBatchA";
const ATTACH_BATCH_SCRIPT_B: &str = "Game.AttachBatchB";
const ATTACH_BATCH_REFERENCE_TYPE: u64 = 0xa77a_c001;

static ATTACH_BATCH_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static ATTACH_BATCH_ENTER_CALLS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static ATTACH_BATCH_RESPONSE_LEN: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static ATTACH_BATCH_RESPONSE_PTR: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static ATTACH_BATCH_DISPATCH_CALLS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static ATTACH_BATCH_EARLY_STATUS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(u32::MAX);
static ATTACH_BATCH_EARLY_COUNT: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(-1);
static ATTACH_BATCH_REJECT_COLLECTION: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static ATTACH_BATCH_COLLECTED: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

unsafe extern "C" fn attach_batch_enter(
    buf_ptr: *const u8,
    buf_len: i32,
    out_buf_ptr: *mut *mut u8,
    out_buf_len: *mut i32,
) -> i32 {
    use std::sync::atomic::Ordering;

    ATTACH_BATCH_ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
    let request = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
    let mut offset = 0usize;
    let mut instances = Vec::new();
    while offset < request.len() {
        let entity_bits = u64::from_le_bytes(request[offset..offset + 8].try_into().unwrap());
        offset += 8;
        let name_len = u16::from_le_bytes(request[offset..offset + 2].try_into().unwrap()) as usize;
        offset += 2;
        let name = std::str::from_utf8(&request[offset..offset + name_len]).unwrap();
        offset += name_len;
        let fields_len =
            u32::from_le_bytes(request[offset..offset + 4].try_into().unwrap()) as usize;
        offset += 4 + fields_len;

        instances.extend_from_slice(&entity_bits.to_le_bytes());
        instances.extend_from_slice(&script_type_id_from_name(name).to_le_bytes());
        instances.extend_from_slice(&(0x5000_u64 + instances.len() as u64).to_le_bytes());
        let mask = if name == ATTACH_BATCH_SCRIPT_A {
            acacia_scripting_core::CallbackMask::CB_AWAKE
        } else {
            0
        };
        instances.extend_from_slice(&mask.to_le_bytes());
        instances.extend_from_slice(&[0; 6]);
    }
    let count = i32::try_from(instances.len() / 32).unwrap();
    ATTACH_BATCH_RESPONSE_LEN.store(instances.len(), Ordering::SeqCst);
    let ptr = instances.as_mut_ptr();
    let len = i32::try_from(instances.len()).unwrap();
    std::mem::forget(instances);
    ATTACH_BATCH_RESPONSE_PTR.store(ptr as usize, Ordering::SeqCst);
    unsafe {
        out_buf_ptr.write(ptr);
        out_buf_len.write(len);
    }
    count
}

unsafe extern "C" fn attach_batch_free(ptr: *mut u8) {
    use std::sync::atomic::Ordering;

    if ptr.is_null() {
        return;
    }
    let len = ATTACH_BATCH_RESPONSE_LEN.swap(0, Ordering::SeqCst);
    ATTACH_BATCH_RESPONSE_PTR.store(0, Ordering::SeqCst);
    unsafe {
        drop(Vec::from_raw_parts(ptr, len, len));
    }
}

unsafe extern "C" fn attach_batch_awake(_gc_handle: u64, entity_bits: u64) {
    use std::sync::atomic::Ordering;

    let collected = acacia_script_cs::ffi::access::write_world(|world| {
        let entity = acacia_core::Entity::from(acacia_scripting_core::FfiEntity(entity_bits));
        let script_type =
            acacia_scripting_core::ScriptTypeId(script_type_id_from_name(ATTACH_BATCH_SCRIPT_A));
        world
            .resource_mut::<acacia_scripting_core::ManagedScriptStore>()
            .fixed_fields_mut(entity, script_type)
            .unwrap()
            .fill(0);
        acacia_script_cs::ffi::script::collect_deferred_script_references_from_world(world, entity)
    })
    .unwrap();
    let (status, count) = match collected {
        Ok(count) => (
            acacia_scripting_core::StatusCode::Ok,
            i32::try_from(count).unwrap(),
        ),
        Err(_) => (acacia_scripting_core::StatusCode::InternalError, -1),
    };
    ATTACH_BATCH_EARLY_STATUS.store(status as u32, Ordering::SeqCst);
    ATTACH_BATCH_EARLY_COUNT.store(count, Ordering::SeqCst);
}

unsafe extern "C" fn attach_batch_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    use std::sync::atomic::Ordering;

    ATTACH_BATCH_DISPATCH_CALLS.fetch_add(1, Ordering::SeqCst);
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let (request, reject) = {
        use acacia_scripting_core::script_packet::{
            DispatchControlRecord, DispatchLifecycleEntry, Opcode, PacketView, RetirementIdentity,
            ScriptDispatchControl,
        };

        let view = PacketView::decode_request(packet).expect("valid attach-batch dispatch packet");
        let request = view.header();
        assert_eq!(request.opcode, Opcode::DispatchControl);
        let controls = view
            .records::<DispatchControlRecord>(
                request.records_offset,
                request.record_count,
                "attach-batch controls",
            )
            .expect("attach-batch controls");
        let mut saw_retirements = false;
        for control in controls {
            match control.control {
                ScriptDispatchControl::Awake => {
                    let entries = view
                        .records::<DispatchLifecycleEntry>(
                            control.entries_offset,
                            control.entry_count,
                            "attach-batch awake entries",
                        )
                        .expect("attach-batch awake entries");
                    for entry in entries {
                        unsafe { attach_batch_awake(entry.gc_handle, entry.entity_bits) };
                    }
                }
                ScriptDispatchControl::RetireReferences => {
                    saw_retirements = true;
                    let entries = view
                        .records::<RetirementIdentity>(
                            control.entries_offset,
                            control.entry_count,
                            "attach-batch retirement entries",
                        )
                        .expect("attach-batch retirement entries");
                    ATTACH_BATCH_COLLECTED
                        .lock()
                        .unwrap()
                        .extend(entries.iter().map(|entry| entry.reference_id));
                }
                _ => {}
            }
        }
        (
            request,
            saw_retirements && ATTACH_BATCH_REJECT_COLLECTION.load(Ordering::SeqCst),
        )
    };

    if reject {
        write_test_dispatch_response(
            packet,
            request,
            acacia_scripting_core::script_packet::PacketStatus::FatalManaged,
            true,
            "attach-batch retirement rejection",
        )
    } else {
        write_test_dispatch_response(
            packet,
            request,
            acacia_scripting_core::script_packet::PacketStatus::Ok,
            false,
            "",
        )
    }
}

fn write_test_dispatch_response(
    packet: &mut [u8],
    request: acacia_scripting_core::script_packet::PacketHeader,
    status: acacia_scripting_core::script_packet::PacketStatus,
    fatal: bool,
    detail: &str,
) -> u32 {
    use acacia_scripting_core::script_packet::{
        PACKET_FLAG_FATAL, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader,
    };

    packet.fill(0);
    let detail_bytes = detail.as_bytes();
    if !detail_bytes.is_empty() {
        packet[PACKET_HEADER_BYTES..PACKET_HEADER_BYTES + detail_bytes.len()]
            .copy_from_slice(detail_bytes);
    }
    let used_bytes = u32::try_from(PACKET_HEADER_BYTES + detail_bytes.len()).unwrap();
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE | if fatal { PACKET_FLAG_FATAL } else { 0 },
        status,
        used_bytes,
        required_bytes: used_bytes,
        record_count: 0,
        records_offset: 0,
        payload_offset: if detail_bytes.is_empty() {
            0
        } else {
            PACKET_HEADER_BYTES as u32
        },
        payload_length: detail_bytes.len() as u32,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(status)
}

fn attach_batch_field_blob(type_id: u64) -> acacia_scripting_core::field_map::FieldBlobEntry {
    acacia_scripting_core::field_map::seal_script_layout_fingerprint(
        acacia_scripting_core::field_map::FieldBlobEntry {
            network_schema_id: 0,
            type_id,
            layout_fingerprint: 0,
            blob_size: 8,
            blob_alignment: 8,
            fields: vec![acacia_scripting_core::field_map::FieldEntry {
                replication: Default::default(),
                type_tag: acacia_scripting_core::field_map::FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Root".to_owned(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 8],
            dynamic_defaults: Vec::new(),
        },
    )
    .expect("seal canonical v1 field-map fixture")
}

fn setup_attach_batch_reference_world() -> (acacia_ecs::World, acacia_core::Entity) {
    use std::collections::BTreeMap;
    use std::sync::atomic::Ordering;

    ATTACH_BATCH_ENTER_CALLS.store(0, Ordering::SeqCst);
    ATTACH_BATCH_RESPONSE_LEN.store(0, Ordering::SeqCst);
    ATTACH_BATCH_RESPONSE_PTR.store(0, Ordering::SeqCst);
    ATTACH_BATCH_DISPATCH_CALLS.store(0, Ordering::SeqCst);
    ATTACH_BATCH_EARLY_STATUS.store(u32::MAX, Ordering::SeqCst);
    ATTACH_BATCH_EARLY_COUNT.store(-1, Ordering::SeqCst);
    ATTACH_BATCH_REJECT_COLLECTION.store(false, Ordering::SeqCst);
    ATTACH_BATCH_COLLECTED.lock().unwrap().clear();

    let script_a =
        acacia_scripting_core::ScriptTypeId(script_type_id_from_name(ATTACH_BATCH_SCRIPT_A));
    let script_b =
        acacia_scripting_core::ScriptTypeId(script_type_id_from_name(ATTACH_BATCH_SCRIPT_B));
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_scripting_core::dispatch::ManagedPlayDispatcher {
        enter: attach_batch_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: attach_batch_free,
    });
    install_test_script_dispatch_scope(&mut world);
    let mut dispatcher = acacia_scripting_core::dispatch::ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(attach_batch_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
    world.insert_resource(acacia_scripting_core::managed_dispatch::ManagedDispatchState::default());
    world.insert_resource(acacia_scripting_core::ManagedScriptStore::new());
    let script_a_blob = attach_batch_field_blob(script_a.0);
    let script_b_blob = attach_batch_field_blob(script_b.0);
    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        script_a,
        ATTACH_BATCH_SCRIPT_A.to_owned(),
        script_a_blob.layout_fingerprint,
        acacia_scripting_core::CallbackMask(acacia_scripting_core::CallbackMask::CB_AWAKE),
    );
    script_types.register_field_blob(script_a, 8, 8, 8);
    script_types.register(
        script_b,
        ATTACH_BATCH_SCRIPT_B.to_owned(),
        script_b_blob.layout_fingerprint,
        acacia_scripting_core::CallbackMask::NONE,
    );
    script_types.register_field_blob(script_b, 8, 8, 8);
    world.insert_resource(script_types);

    let reference_blob = acacia_scripting_core::field_map::FieldBlobEntry {
        network_schema_id: 0,
        fields: vec![acacia_scripting_core::field_map::FieldEntry {
            replication: Default::default(),
            type_tag: acacia_scripting_core::field_map::FIELD_TAG_REFERENCE_RID,
            ecs_offset: 0,
            name: "Next".to_owned(),
        }],
        ..attach_batch_field_blob(ATTACH_BATCH_REFERENCE_TYPE)
    };
    let contract = acacia_scripting_core::field_map::ReferenceContract {
        declared_type: "Game.AttachBatchReference".to_owned(),
        implementers: vec![acacia_scripting_core::field_map::ReferenceImplementer {
            full_name: "Game.AttachBatchReference".to_owned(),
            type_id: ATTACH_BATCH_REFERENCE_TYPE,
        }],
    };
    let bindings = vec![
        acacia_scripting_core::field_map::ReferenceBinding {
            owner_kind: acacia_scripting_core::field_map::SerializedTypeOwnerKind::Script,
            owner_type_id: script_a.0,
            field_name: "Root".to_owned(),
            role: acacia_scripting_core::field_map::ReferenceFieldRole::Fixed,
            contract_id: acacia_scripting_core::field_map::ReferenceContractId(0),
        },
        acacia_scripting_core::field_map::ReferenceBinding {
            owner_kind: acacia_scripting_core::field_map::SerializedTypeOwnerKind::Script,
            owner_type_id: script_b.0,
            field_name: "Root".to_owned(),
            role: acacia_scripting_core::field_map::ReferenceFieldRole::Fixed,
            contract_id: acacia_scripting_core::field_map::ReferenceContractId(0),
        },
        acacia_scripting_core::field_map::ReferenceBinding {
            owner_kind: acacia_scripting_core::field_map::SerializedTypeOwnerKind::Reference,
            owner_type_id: ATTACH_BATCH_REFERENCE_TYPE,
            field_name: "Next".to_owned(),
            role: acacia_scripting_core::field_map::ReferenceFieldRole::Fixed,
            contract_id: acacia_scripting_core::field_map::ReferenceContractId(0),
        },
    ];
    let mut field_map = acacia_scripting_core::field_map::FieldMapResource::from_metadata(
        acacia_scripting_core::field_map::seal_field_map_metadata_layout_fingerprints(
            acacia_scripting_core::field_map::FieldMapMetadata {
                script_types: vec![script_a_blob, script_b_blob],
                reference_types: vec![acacia_scripting_core::field_map::ReferenceTypeEntry {
                    full_name: "Game.AttachBatchReference".to_owned(),
                    factory_eligible: true,
                    field_blob: reference_blob,
                }],
                reference_contracts: vec![contract],
                reference_bindings: bindings,
            },
        )
        .expect("seal attach-batch reference metadata"),
    );
    field_map.register_name(ATTACH_BATCH_SCRIPT_A.to_owned(), script_a.0);
    field_map.register_name(ATTACH_BATCH_SCRIPT_B.to_owned(), script_b.0);
    let schema = field_map.reference_schema();
    world.insert_resource(field_map);

    let entity = world.spawn();
    acacia_scripting_core::ScriptReferenceTable::register(&mut world);
    let mut table = acacia_scripting_core::ScriptReferenceTable::new(schema);
    table.bind_entity(entity).unwrap();
    let one = table.create(ATTACH_BATCH_REFERENCE_TYPE).unwrap();
    let two = table.create(ATTACH_BATCH_REFERENCE_TYPE).unwrap();
    let three = table.create(ATTACH_BATCH_REFERENCE_TYPE).unwrap();
    let four = table.create(ATTACH_BATCH_REFERENCE_TYPE).unwrap();
    let payload = |target: acacia_scripting_core::ReferenceId| {
        acacia_scripting_core::ReferencePayload::new(
            target.get().to_le_bytes().to_vec(),
            BTreeMap::new(),
        )
    };
    let mut transaction = table.transaction();
    transaction.replace_payload(one, payload(two)).unwrap();
    transaction.replace_payload(two, payload(one)).unwrap();
    transaction.replace_payload(three, payload(four)).unwrap();
    transaction.replace_payload(four, payload(three)).unwrap();
    transaction.commit().unwrap();
    for (reference, handle) in [(one, 0x101), (two, 0x102), (three, 0x103), (four, 0x104)] {
        table
            .try_install_gc_handle(reference, acacia_scripting_core::GCHandle(handle))
            .unwrap();
    }
    world.add_component(entity, table);

    acacia_scripting_core::PendingScriptFields::register(&mut world);
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    let fields = acacia_scripting_core::field_tlv::encode_fields(&[(
        "Root".to_owned(),
        acacia_scripting_core::field_tlv::AuthoredValue::Integer(1),
    )]);
    pending.insert_authored_fields(ATTACH_BATCH_SCRIPT_A.to_owned(), fields.clone());
    pending.insert_authored_fields(ATTACH_BATCH_SCRIPT_B.to_owned(), fields);
    world.add_component(entity, pending);
    (world, entity)
}

mod tests;
