use super::*;
pub(crate) use std::cell::{Cell, RefCell};

thread_local! {
    pub(crate) static AWAKE_COUNT: Cell<u32> = const { Cell::new(0) };
    pub(crate) static ENABLE_COUNT: Cell<u32> = const { Cell::new(0) };
    pub(crate) static DISABLE_COUNT: Cell<u32> = const { Cell::new(0) };
    pub(crate) static DESTROY_COUNT: Cell<u32> = const { Cell::new(0) };
    pub(crate) static AWAKE_BLOB_BITS: Cell<Option<u32>> = const { Cell::new(None) };
    pub(crate) static AWAKE_DYNAMIC_FIELD: RefCell<Option<(u8, Vec<u8>)>> = const { RefCell::new(None) };
    pub(crate) static CALLBACK_ORDER: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    pub(crate) static BIND_ATTACHMENTS: RefCell<Vec<DispatchAttachmentEntry>> = const { RefCell::new(Vec::new()) };
    pub(crate) static AWAKE_HOOK: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    pub(crate) static ENABLE_HOOK: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    pub(crate) static DISABLE_HOOK: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    pub(crate) static DESTROY_HOOK: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    pub(crate) static PHASE_HOOK: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    pub(crate) static DESTROYED_ENTITIES: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

pub(crate) type LifecycleHook = fn(u64, u64);

pub(crate) fn reset_lifecycle_counts() {
    AWAKE_COUNT.with(|c| c.set(0));
    ENABLE_COUNT.with(|c| c.set(0));
    DISABLE_COUNT.with(|c| c.set(0));
    DESTROY_COUNT.with(|c| c.set(0));
    AWAKE_BLOB_BITS.with(|c| c.set(None));
    AWAKE_DYNAMIC_FIELD.with(|c| *c.borrow_mut() = None);
    CALLBACK_ORDER.with(|c| c.borrow_mut().clear());
    BIND_ATTACHMENTS.with(|entries| entries.borrow_mut().clear());
    DESTROYED_ENTITIES.with(|entities| entities.borrow_mut().clear());
    PHASE_HOOK.with(|hook| hook.set(None));
}

pub(crate) fn destroyed_entities() -> Vec<u64> {
    DESTROYED_ENTITIES.with(|entities| entities.borrow().clone())
}

pub(crate) fn mock_awake(_gc: u64, _e: u64) {
    AWAKE_COUNT.with(|c| c.set(c.get() + 1));
    CALLBACK_ORDER.with(|c| c.borrow_mut().push("awake"));
}

pub(crate) fn mock_enable(_gc: u64, _e: u64) {
    ENABLE_COUNT.with(|c| c.set(c.get() + 1));
    CALLBACK_ORDER.with(|c| c.borrow_mut().push("enable"));
}

pub(crate) fn mock_disable(_gc: u64, _e: u64) {
    DISABLE_COUNT.with(|c| c.set(c.get() + 1));
}

pub(crate) fn mock_destroy(_gc: u64, _e: u64) {
    DESTROY_COUNT.with(|c| c.set(c.get() + 1));
}

pub(crate) fn mock_phase_disables_script(_gc: u64, entity_bits: u64) {
    let identity = acacia_scripting_core::ffi::access::read_world(|world| {
        script_attachment_identity(world, FfiEntity(entity_bits), TYPE_ID)
    })
    .expect("phase callback must retain world access");
    assert_eq!(
        acacia_script_set_enabled(FfiEntity(entity_bits), TYPE_ID, identity, FfiBool::FALSE,),
        StatusCode::Ok
    );
    assert_eq!(
        DISABLE_COUNT.with(Cell::get),
        0,
        "script-originated lifecycle controls must wait for the phase callback to return"
    );
}

pub(crate) fn capture_awake_blob(entity_bits: u64) {
    let bits = acacia_scripting_core::ffi::access::read_world(|world| {
        let entity = acacia_core::Entity::from(FfiEntity(entity_bits));
        let bytes: [u8; 4] = world
            .get_resource::<ManagedScriptStore>()?
            .get(entity, ScriptTypeId::from(TYPE_ID))?
            .fixed_fields()
            .try_into()
            .ok()?;
        Some(u32::from_ne_bytes(bytes))
    })
    .flatten();
    if let Some(bits) = bits {
        AWAKE_BLOB_BITS.with(|cell| cell.set(Some(bits)));
    }
}

pub(crate) fn mock_awake_reads_blob(gc_handle: u64, entity_bits: u64) {
    capture_awake_blob(entity_bits);
    mock_awake(gc_handle, entity_bits);
}

pub(crate) fn capture_awake_dynamic_label(entity_bits: u64) {
    let value = acacia_scripting_core::ffi::access::read_world(|world| {
        world
            .get_resource::<ManagedScriptStore>()?
            .dynamic_fields(acacia_core::Entity::from(FfiEntity(entity_bits)))?
            .get(TYPE_ID.0, "Label")
            .map(|value| (value.encoding as u8, value.bytes.clone()))
    })
    .flatten();
    if let Some(value) = value {
        AWAKE_DYNAMIC_FIELD.with(|cell| *cell.borrow_mut() = Some(value));
    }
}

pub(crate) fn mock_awake_reads_dynamic_label(gc_handle: u64, entity_bits: u64) {
    capture_awake_dynamic_label(entity_bits);
    mock_awake(gc_handle, entity_bits);
}

pub(crate) fn mock_awake_reads_native_defaults(gc_handle: u64, entity_bits: u64) {
    capture_awake_blob(entity_bits);
    capture_awake_dynamic_label(entity_bits);
    mock_awake(gc_handle, entity_bits);
}

pub(crate) unsafe extern "C" fn mock_lifecycle_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    if packet_ptr.is_null() || packet_len < PACKET_HEADER_BYTES as u32 {
        return u32::from(PacketStatus::InvalidPacket);
    }
    // SAFETY: this mock is only installed as `ScriptDispatcher::dispatch_packet`, and every native
    // crossing (`managed_dispatch::response::invoke`, `ManagedPhasePacket`, `ManagedControlPacket`)
    // calls it with the pointer and exact length of its own packet Vec, mutably borrowed for the
    // call. With the null check above, the bytes are initialized, writable, exclusive to this
    // callback, and u8 needs no alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request_header = match PacketHeader::decode(packet) {
        Ok(header) => header,
        Err(_) => return u32::from(PacketStatus::InvalidPacket),
    };
    let status = match PacketView::decode_request(packet) {
        Ok(view) => match view.header().opcode {
            Opcode::DispatchControl => dispatch_lifecycle_controls(&view),
            Opcode::DispatchPhase => validate_lifecycle_phase(&view),
            _ => Err(acacia_scripting_core::script_packet::WireError::InvalidSemantics(
                "lifecycle test dispatcher received a non-dispatch opcode",
            )),
        }
        .map_or(PacketStatus::InvalidPacket, |()| PacketStatus::Ok),
        Err(_) => PacketStatus::InvalidPacket,
    };
    packet.fill(0);
    let response = PacketHeader {
        opcode: request_header.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request_header.request_id,
        transaction_id: 0,
        storage_epoch: request_header.storage_epoch,
    };
    if response.encode(packet).is_err() {
        return u32::from(PacketStatus::Internal);
    }
    u32::from(status)
}

pub(crate) fn validate_lifecycle_phase(view: &PacketView<'_>) -> WireResult<()> {
    view.validate_top_level::<DispatchPhaseRecord>()?;
    let header = view.header();
    let phase = view.records::<DispatchPhaseRecord>(header.records_offset, 1, "lifecycle test phase")?[0];
    let entries =
        view.records::<DispatchPhaseEntry>(phase.entries_offset, phase.entry_count, "lifecycle test phase entries")?;
    phase.validate_entries(&entries)?;
    if let Some(hook) = PHASE_HOOK.with(Cell::get) {
        for entry in entries {
            if entry.flags & PHASE_ENTRY_FLAG_INVOKE != 0 {
                hook(entry.gc_handle, entry.entity_bits);
            }
        }
    }
    Ok(())
}

pub(crate) fn dispatch_lifecycle_controls(view: &PacketView<'_>) -> WireResult<()> {
    view.validate_top_level::<DispatchControlRecord>()?;
    let header = view.header();
    let controls =
        view.records::<DispatchControlRecord>(header.records_offset, header.record_count, "lifecycle test controls")?;
    for control in controls {
        if control.control == ScriptDispatchControl::BindAttachment {
            let entries = view.records::<DispatchAttachmentEntry>(
                control.entries_offset,
                control.entry_count,
                "lifecycle test attachment entries",
            )?;
            BIND_ATTACHMENTS.with(|captured| captured.borrow_mut().extend(entries));
            CALLBACK_ORDER.with(|order| order.borrow_mut().push("bind"));
            continue;
        }
        let hook = match control.control {
            ScriptDispatchControl::Awake => AWAKE_HOOK.with(Cell::get),
            ScriptDispatchControl::Enable => ENABLE_HOOK.with(Cell::get),
            ScriptDispatchControl::Disable => DISABLE_HOOK.with(Cell::get),
            ScriptDispatchControl::Destroy => DESTROY_HOOK.with(Cell::get),
            ScriptDispatchControl::EntityDestroyed => {
                DESTROYED_ENTITIES.with(|entities| entities.borrow_mut().push(control.context_entity_bits));
                None
            }
            ScriptDispatchControl::BeginFrame
            | ScriptDispatchControl::EndFrame
            | ScriptDispatchControl::RetireReferences
            | ScriptDispatchControl::PumpEvents
            | ScriptDispatchControl::ApplicationQuit
            | ScriptDispatchControl::ApplicationFocusGained
            | ScriptDispatchControl::ApplicationFocusLost
            | ScriptDispatchControl::ApplicationSuspended
            | ScriptDispatchControl::ApplicationResumed
            | ScriptDispatchControl::LowMemory
            | ScriptDispatchControl::BindAttachment
            | ScriptDispatchControl::InvokeMethod
            | ScriptDispatchControl::InputFixedStep
            | ScriptDispatchControl::DispatchUIEvent
            | ScriptDispatchControl::ReleaseGCHandles
            | ScriptDispatchControl::InputProviders
            | ScriptDispatchControl::FixedUpdateWaits
            | ScriptDispatchControl::EndOfFrameWaits => None,
        };
        let Some(hook) = hook else {
            continue;
        };
        let entries = view.records::<DispatchLifecycleEntry>(
            control.entries_offset,
            control.entry_count,
            "lifecycle test entries",
        )?;
        for entry in entries {
            hook(entry.gc_handle, entry.entity_bits);
        }
    }
    Ok(())
}

pub(crate) fn setup_world_with_lifecycle() -> World {
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(mock_lifecycle_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
        crate::systems::run_script_dispatch_scope_dyn,
    ));
    AWAKE_HOOK.with(|hook| hook.set(Some(mock_awake)));
    ENABLE_HOOK.with(|hook| hook.set(Some(mock_enable)));
    DISABLE_HOOK.with(|hook| hook.set(Some(mock_disable)));
    DESTROY_HOOK.with(|hook| hook.set(Some(mock_destroy)));
    // Managed script teardown now fires exclusively via the ECS despawn observer
    // (the production `ScriptingPlugin` installs it at the same point it installs
    // the dispatcher); install it here so despawns exercise real teardown.
    crate::systems::install_script_teardown_observer(&mut world);
    // The production `ScriptingPlugin` installs the clone observer at the same
    // point; install it here so entity clones exercise real script re-shelling.
    crate::systems::install_script_clone_observer(&mut world);
    world
}
