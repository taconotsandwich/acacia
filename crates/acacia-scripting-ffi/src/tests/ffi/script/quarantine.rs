use super::support::*;

/// Stage two script types against a field map that ships only the first, so the
/// commit registers the shipped one and quarantines the other.
fn commit_one_quarantined_script(scope: &mut WorldScope, shipped: &str, quarantined: &str) {
    let shipped_entry = fixed_i32_field_map_entry(shipped, "Value");
    let quarantined_entry = fixed_i32_field_map_entry(quarantined, "Value");

    assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
    for (entry, name) in [(&shipped_entry, shipped), (&quarantined_entry, quarantined)] {
        assert_eq!(
            register_type_with_metadata(
                FfiScriptTypeId(entry.type_id),
                name,
                entry.layout_fingerprint,
            ),
            StatusCode::Ok
        );
    }
    let path = write_field_map(
        std::slice::from_ref(&shipped_entry),
        &[(shipped, shipped_entry.type_id)],
    );
    assert_eq!(
        call_field_map_load(&path),
        StatusCode::Ok,
        "{}",
        acacia_scripting_core::error_buffer::peek_last_error()
    );
    remove_field_map_pair(&path);

    scope.with_mut(|world| assert_eq!(world.resource::<ScriptQuarantine>().len(), 1));
}

fn read_name(index: i32, capacity: usize) -> (i32, Vec<u8>) {
    let mut buffer = vec![0u8; capacity];
    let written =
        // SAFETY: `buffer` is a live Vec of exactly `capacity` zeroed bytes owned by this frame,
        // and that same `capacity` is passed as `buf_len`, so `out_buf` points to at least
        // `buf_len` writable bytes as the `# Safety` contract requires; callers pass short
        // script-name lengths that fit in i32.
        unsafe { acacia_script_quarantine_get_name(index, buffer.as_mut_ptr(), capacity as i32) };
    (written, buffer)
}

#[test]
fn quarantine_inventory_reports_the_refused_script_name() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let quarantined = "Game.QuarantinedInventoryScript";
        commit_one_quarantined_script(scope, "Game.ShippedInventoryScript", quarantined);

        assert_eq!(acacia_script_quarantine_count(), 1);
        let (written, buffer) = read_name(0, quarantined.len());
        assert_eq!(written, quarantined.len() as i32);
        assert_eq!(&buffer[..written as usize], quarantined.as_bytes());
    })
    .expect("no world is bound");
}

#[test]
fn quarantine_name_probe_reports_the_required_length_without_writing() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let quarantined = "Game.QuarantinedProbeScript";
        commit_one_quarantined_script(scope, "Game.ShippedProbeScript", quarantined);

        // SAFETY: the `# Safety` contract explicitly allows a null `out_buf`; the export then only
        // returns the negated required length and writes nothing.
        let required = unsafe { acacia_script_quarantine_get_name(0, std::ptr::null_mut(), 0) };
        assert_eq!(required, -(quarantined.len() as i32));

        let (truncated, buffer) = read_name(0, quarantined.len() - 1);
        assert_eq!(truncated, -(quarantined.len() as i32));
        assert!(
            buffer.iter().all(|byte| *byte == 0),
            "a too-small buffer must be left untouched"
        );
    })
    .expect("no world is bound");
}

#[test]
fn quarantine_name_index_past_the_inventory_reports_nothing() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        commit_one_quarantined_script(
            scope,
            "Game.ShippedIndexScript",
            "Game.QuarantinedIndexScript",
        );

        assert_eq!(read_name(1, 64).0, 0);
        assert_eq!(read_name(-1, 64).0, 0);
    })
    .expect("no world is bound");
}

#[test]
fn a_world_without_a_quarantine_reports_an_empty_inventory() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_script_quarantine_count(), 0);
        assert_eq!(read_name(0, 64).0, 0);
    })
    .expect("no world is bound");
}

#[test]
fn quarantine_inventory_reports_an_absent_world_distinctly_from_an_empty_one() {
    assert_eq!(acacia_script_quarantine_count(), -1);
    assert_eq!(read_name(0, 64).0, i32::MIN);
}
