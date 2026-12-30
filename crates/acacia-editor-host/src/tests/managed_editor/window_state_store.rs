use super::*;

/// The window fields of a window that stores none: an empty value tree.
fn no_fields() -> Vec<u8> {
    acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap()
}

fn location_in(directory: &tempfile::TempDir, project_identity: &str) -> EditorWindowStateLocation {
    EditorWindowStateLocation {
        project_identity: project_identity.into(),
        file: directory.path().join("window-state.bin").to_str().unwrap().into(),
    }
}

fn sample_linked(id: &str) -> Value {
    json!({
        "id": id,
        "declarationId": id,
        "fields": no_fields(),
        "title": "Saved",
        "minSize": [240.0, 120.0],
        "maxSize": [null, null],
        "unsaved": false,
        "updateInterval": {"secs": 0, "nanos": 100_000_000}
    })
}

fn sample_managed(id: &str, payload: Vec<u8>) -> ManagedWindowState {
    ManagedWindowState {
        id: id.into(),
        declaration_id: "window".into(),
        type_name: "Fixture:Window".into(),
        payload,
        properties: None,
    }
}

#[test]
fn provider_keys_preserve_foreign_payloads_even_when_instance_ids_match() {
    let directory = tempfile::tempdir().unwrap();
    let location = location_in(&directory, "project");
    let managed = ManagedWindowState {
        id: "same".into(),
        declaration_id: "same".into(),
        type_name: "Fixture:Window".into(),
        payload: vec![42],
        properties: None,
    };
    write_managed(&location, std::slice::from_ref(&managed)).unwrap();
    let native = json!({"windows": [sample_linked("same")]});
    write(&location, "Linked", &native).unwrap();
    let entries = read_entries(&location).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(read_managed(&location).unwrap(), (vec![managed.clone()], vec![]));
    assert_eq!(read(&location, "Linked").unwrap(), (native.clone(), vec![]));

    // Writing CoreClr preserves Linked with identical instance id, and clearing
    // CoreClr leaves Linked untouched.
    let updated = ManagedWindowState {
        payload: vec![99],
        ..managed.clone()
    };
    write_managed(&location, std::slice::from_ref(&updated)).unwrap();
    assert_eq!(read(&location, "Linked").unwrap(), (native.clone(), vec![]));
    assert_eq!(read_managed(&location).unwrap(), (vec![updated], vec![]));
    write_managed(&location, &[]).unwrap();
    assert_eq!(read_managed(&location).unwrap(), (vec![], vec![]));
    assert_eq!(read(&location, "Linked").unwrap(), (native, vec![]));

    // Clearing Linked preserves CoreClr.
    write_managed(&location, std::slice::from_ref(&managed)).unwrap();
    write(&location, "Linked", &json!({"windows": []})).unwrap();
    assert_eq!(read_managed(&location).unwrap(), (vec![managed], vec![]));
}

#[test]
fn invalid_or_unsupported_entries_are_ignored_once_without_loading_their_payload() {
    let directory = tempfile::tempdir().unwrap();
    let location = location_in(&directory, "project");
    let unsupported = ENTRY_VERSION + 1;
    let mut unknown_entry = ENTRY_MAGIC.to_vec();
    unknown_entry.extend(unsupported.to_le_bytes());
    let reason = format!("Window entry: unsupported version {unsupported}; expected {ENTRY_VERSION}");
    for (payload, reason) in [(vec![1, 2], None), (unknown_entry, Some(reason.as_str()))] {
        write_entries(
            &location,
            &[Entry {
                provider: "Linked".into(),
                id: "window".into(),
                declaration: "window".into(),
                type_name: "Window".into(),
                payload,
            }],
        )
        .unwrap();
        let (state, reports) = read(&location, "Linked").unwrap();
        assert_eq!(state, json!({"windows": []}));
        assert_eq!(reports.len(), 1);
        if let Some(reason) = reason {
            assert!(reports[0].ends_with(reason), "{reports:?}");
        }
    }
}

#[test]
fn checksum_project_identity_and_file_version_are_checked_before_entries() {
    let directory = tempfile::tempdir().unwrap();
    let location = location_in(&directory, "project");
    write_entries(&location, &[]).unwrap();
    let valid = std::fs::read(&location.file).unwrap();
    assert!(
        read_entries(&EditorWindowStateLocation {
            project_identity: "other".into(),
            ..location.clone()
        })
        .unwrap_err()
        .contains("another project")
    );
    let mut bad_magic = valid.clone();
    bad_magic[0] ^= 1;
    let mut unsupported_version = valid.clone();
    let next_version = VERSION + 1;
    unsupported_version[4..6].copy_from_slice(&next_version.to_le_bytes());
    let mut unsupported_codec = valid.clone();
    let next_codec = CODEC_VERSION + 1;
    unsupported_codec[6..8].copy_from_slice(&next_codec.to_le_bytes());
    let mut bad_length = valid.clone();
    bad_length[8..12].copy_from_slice(&0i32.to_le_bytes());
    let mut bad_checksum = valid.clone();
    *bad_checksum.last_mut().unwrap() ^= 1;
    let mut truncated = valid.clone();
    truncated.pop();
    let mut trailing = valid.clone();
    trailing.push(0);
    for (bytes, error) in [
        (bad_magic, "Unsupported window state format".to_owned()),
        (
            unsupported_version,
            format!("Window state: unsupported version {next_version}; expected {VERSION}"),
        ),
        (
            unsupported_codec,
            format!("Window state codec: unsupported version {next_codec}; expected {CODEC_VERSION}"),
        ),
        (bad_length, "Trailing window state data".to_owned()),
        (bad_checksum, "Window state checksum mismatch".to_owned()),
        (truncated, "Truncated window state".to_owned()),
        (trailing, "Trailing window state data".to_owned()),
    ] {
        std::fs::write(&location.file, bytes).unwrap();
        assert_eq!(read_entries(&location).unwrap_err(), error);
    }
}

#[test]
fn a_failed_pending_write_preserves_the_previous_foreign_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let location = location_in(&directory, "project");
    let managed = sample_managed("window", vec![42]);
    write_managed(&location, &[managed]).unwrap();
    let before = std::fs::read(&location.file).unwrap();
    std::fs::create_dir(format!("{}.pending", location.file)).unwrap();
    assert!(write(&location, "Linked", &json!({"windows": []})).is_err());
    assert!(write_managed(&location, &[sample_managed("window", vec![7])]).is_err());
    assert_eq!(std::fs::read(&location.file).unwrap(), before);
}

#[test]
fn incomplete_pending_file_leaves_snapshot_readable_and_is_replaced_on_write() {
    let directory = tempfile::tempdir().unwrap();
    let location = location_in(&directory, "project");
    let first = sample_managed("window", vec![42]);
    write_managed(&location, std::slice::from_ref(&first)).unwrap();
    std::fs::write(format!("{}.pending", location.file), [1u8, 2]).unwrap();
    assert_eq!(read_managed(&location).unwrap(), (vec![first], vec![]));
    let second = sample_managed("window", vec![7]);
    write_managed(&location, std::slice::from_ref(&second)).unwrap();
    assert_eq!(read_managed(&location).unwrap(), (vec![second], vec![]));
}

#[test]
fn missing_state_is_empty_without_creating_directories() {
    let directory = tempfile::tempdir().unwrap();
    let missing_dir = directory.path().join("never-created");
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        file: missing_dir.join("window-state.bin").to_str().unwrap().into(),
    };
    assert_eq!(read_managed(&location).unwrap(), (vec![], vec![]));
    assert_eq!(read(&location, "Linked").unwrap(), (json!({"windows": []}), vec![]));
    assert!(!missing_dir.exists());
}

#[test]
fn duplicate_incoming_instances_cannot_replace_a_valid_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let location = location_in(&directory, "project");
    let original = sample_managed("window", vec![42]);
    write_managed(&location, std::slice::from_ref(&original)).unwrap();
    let before = std::fs::read(&location.file).unwrap();
    assert_eq!(
        write_managed(&location, &[original.clone(), sample_managed("window", vec![7])]).unwrap_err(),
        "Duplicate window state instance id"
    );
    assert_eq!(std::fs::read(&location.file).unwrap(), before);
}

#[test]
fn managed_windows_round_trip_independent_instances_and_partial_properties() {
    let directory = tempfile::tempdir().unwrap();
    let location = location_in(&directory, "project");
    let first = ManagedWindowState {
        id: "window".into(),
        declaration_id: "window".into(),
        type_name: "Fixture:Window".into(),
        payload: vec![42],
        properties: Some(SavedWindowProperties {
            title: Some("Runtime Title".into()),
            min_size: None,
            max_size: None,
            has_unsaved_changes: None,
            update_interval_ticks: None,
        }),
    };
    let extra = ManagedWindowState {
        id: "window:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
        declaration_id: "window".into(),
        type_name: "Fixture:Window".into(),
        payload: vec![7],
        properties: Some(SavedWindowProperties {
            title: Some("Extra".into()),
            min_size: Some(SavedWindowSize {
                width: 420.0,
                height: 260.0,
            }),
            max_size: Some(SavedWindowMaxSize {
                width: Some(640.0),
                height: None,
            }),
            has_unsaved_changes: Some(true),
            update_interval_ticks: Some(250_000),
        }),
    };
    let bare = ManagedWindowState {
        id: "bare".into(),
        declaration_id: "bare".into(),
        type_name: "Fixture:Bare".into(),
        payload: vec![],
        properties: None,
    };
    write_managed(&location, &[first.clone(), extra.clone(), bare.clone()]).unwrap();
    assert_eq!(read_managed(&location).unwrap(), (vec![first, extra, bare], vec![]));
}

#[test]
fn corrupt_linked_entry_metadata_is_ignored_before_it_reaches_plugin_startup() {
    let directory = tempfile::tempdir().unwrap();
    let location = location_in(&directory, "project");
    let mut payload = ENTRY_MAGIC.to_vec();
    payload.extend(ENTRY_VERSION.to_le_bytes());
    blob(&mut payload, &no_fields()).unwrap();
    blob(&mut payload, br#"{"title":"incomplete"}"#).unwrap();
    write_entries(
        &location,
        &[Entry {
            provider: "Linked".into(),
            id: "window".into(),
            declaration: "window".into(),
            type_name: "Window".into(),
            payload,
        }],
    )
    .unwrap();
    let (state, reports) = read(&location, "Linked").unwrap();
    assert_eq!(state, json!({"windows": []}));
    assert_eq!(reports.len(), 1);
}

#[test]
fn validate_rejects_zero_window_instance_suffix_and_accepts_positive() {
    let zero = Entry {
        provider: "Linked".into(),
        id: "panel:0".into(),
        declaration: "panel".into(),
        type_name: "Window".into(),
        payload: no_fields(),
    };
    assert_eq!(validate(&zero).unwrap_err(), "Invalid window instance id");

    let one = Entry {
        id: "panel:1".into(),
        ..zero
    };
    assert!(validate(&one).is_ok());
}

#[test]
fn validate_accepts_only_the_managed_and_linked_providers() {
    let entry = |provider: &str| Entry {
        provider: provider.into(),
        id: "panel".into(),
        declaration: "panel".into(),
        type_name: "Window".into(),
        payload: no_fields(),
    };
    assert!(validate(&entry("CoreClr")).is_ok());
    assert!(validate(&entry("Linked")).is_ok());
    for provider in ["Rust", "Native"] {
        assert_eq!(validate(&entry(provider)).unwrap_err(), "Unknown window state provider");
    }
}

fn framed_window_state(body: &[u8]) -> Vec<u8> {
    let mut bytes = b"AEWS".to_vec();
    bytes.extend(VERSION.to_le_bytes());
    bytes.extend(CODEC_VERSION.to_le_bytes());
    blob(&mut bytes, body).unwrap();
    bytes.extend(Sha256::digest(body));
    bytes
}

#[test]
fn string_length_varint_rejects_fifth_byte_overflow_and_accepts_max_four_bits() {
    let directory = tempfile::tempdir().unwrap();
    let location = location_in(&directory, "");

    let mut overflow_body = vec![0x80, 0x80, 0x80, 0x80, 0x10];
    overflow_body.extend(0i32.to_le_bytes());
    std::fs::write(&location.file, framed_window_state(&overflow_body)).unwrap();
    assert_eq!(
        read_entries(&location).unwrap_err(),
        "Invalid window state string length"
    );

    let max_four_bit_body = vec![0x80, 0x80, 0x80, 0x80, 0x0f];
    std::fs::write(&location.file, framed_window_state(&max_four_bit_body)).unwrap();
    assert_eq!(read_entries(&location).unwrap_err(), "Truncated window state");
}

fn raw_body(project_identity: &str, raw_entries: &[(&str, &str, &str, &str, &[u8])]) -> Vec<u8> {
    let mut body = vec![];
    string(&mut body, project_identity).unwrap();
    body.extend((raw_entries.len() as i32).to_le_bytes());
    for (provider, id, declaration, type_name, payload) in raw_entries {
        for value in [provider, id, declaration, type_name] {
            string(&mut body, value).unwrap();
        }
        blob(&mut body, payload).unwrap();
    }
    body
}

#[test]
fn corrupt_envelope_is_quarantined_on_read_and_write_without_overwriting_backup() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("window-state.bin");
    let location = location_in(&directory, "project");
    let first_corrupt = b"not-a-valid-window-state".to_vec();
    std::fs::write(&file, &first_corrupt).unwrap();

    assert!(read(&location, "Linked").is_err());
    assert!(!file.exists(), "corrupt file must be moved aside on read");
    let first_quarantine = directory.path().join("window-state.bin.corrupt");
    assert_eq!(std::fs::read(&first_quarantine).unwrap(), first_corrupt);

    // A second read sees no file and reports corruption only once.
    assert_eq!(read(&location, "Linked").unwrap(), (json!({"windows": []}), vec![]));

    // Writing a valid state does not overwrite the quarantined copy.
    let valid_window = json!({"windows": [sample_linked("panel")]});
    write(&location, "Linked", &valid_window).unwrap();
    assert_eq!(read(&location, "Linked").unwrap(), (valid_window.clone(), vec![]));
    assert_eq!(std::fs::read(&first_quarantine).unwrap(), first_corrupt);

    // Writing over an unquarantined corrupt file quarantines it to a new slot
    // without overwriting the earlier quarantined backup.
    let mut second_corrupt = std::fs::read(&file).unwrap();
    *second_corrupt.last_mut().unwrap() ^= 0xff;
    std::fs::write(&file, &second_corrupt).unwrap();
    write(&location, "Linked", &valid_window).unwrap();
    assert_eq!(read(&location, "Linked").unwrap(), (valid_window, vec![]));
    assert_eq!(std::fs::read(&first_quarantine).unwrap(), first_corrupt);
    let second_quarantine = directory.path().join("window-state.bin.corrupt.1");
    assert_eq!(std::fs::read(&second_quarantine).unwrap(), second_corrupt);
}

#[test]
fn per_entry_validation_and_duplicate_errors_are_isolated_per_provider() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("window-state.bin");
    let location = location_in(&directory, "project");
    let ok_linked_window = sample_linked("ok.linked");
    write(&location, "Linked", &json!({"windows": [ok_linked_window]})).unwrap();
    let ok_linked_payload = read_entries(&location).unwrap().pop().unwrap().payload;
    let ok_managed = ManagedWindowState {
        id: "coreclr.win".into(),
        declaration_id: "coreclr.win".into(),
        type_name: "Fixture:Window".into(),
        payload: vec![42],
        properties: None,
    };
    let ok_managed_payload = encode_entry_payload(&ok_managed.payload, None).unwrap();

    let body = raw_body(
        "project",
        &[
            (
                "CoreClr",
                "coreclr.win",
                "coreclr.win",
                "Fixture:Window",
                &ok_managed_payload,
            ),
            ("Linked", "bad.linked", "", "BadWindow", &ok_linked_payload),
            ("Linked", "ok.linked", "ok.linked", "ok.linked", &ok_linked_payload),
            ("Linked", "ok.linked", "ok.linked", "ok.linked", &ok_linked_payload),
        ],
    );
    std::fs::write(&file, framed_window_state(&body)).unwrap();

    let (state, reports) = read(&location, "Linked").unwrap();
    assert_eq!(state, json!({"windows": [ok_linked_window]}));
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert!(
        !directory.path().join("window-state.bin.corrupt").exists(),
        "entry-level validation errors must not quarantine a valid envelope"
    );

    // CoreClr entry loads cleanly with zero CoreClr warnings and survives a Linked write.
    assert_eq!(read_managed(&location).unwrap(), (vec![ok_managed.clone()], vec![]));
    write(&location, "Linked", &json!({"windows": []})).unwrap();
    assert_eq!(read_managed(&location).unwrap(), (vec![ok_managed], vec![]));
}

#[cfg(unix)]
#[test]
fn failed_quarantine_keeps_corrupt_file_intact_and_reports_reason_on_read_and_write() {
    use std::os::unix::fs::PermissionsExt;

    struct RestorePermissions(std::path::PathBuf);
    impl Drop for RestorePermissions {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
    }

    let directory = tempfile::tempdir().unwrap();
    let locked = directory.path().join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    let file = locked.join("window-state.bin");
    let corrupt_bytes = b"corrupt-keep-intact";
    std::fs::write(&file, corrupt_bytes).unwrap();
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        file: file.display().to_string(),
    };

    let _restore = RestorePermissions(locked.clone());
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();

    let read_err = read(&location, "Linked").unwrap_err();
    assert!(
        read_err.contains("quarantine"),
        "read error must report why corrupt file could not be quarantined: {read_err}"
    );
    assert_eq!(
        std::fs::read(&file).unwrap(),
        corrupt_bytes,
        "corrupt file must remain intact when quarantine fails on read"
    );

    let write_err = write(&location, "Linked", &json!({"windows": []})).unwrap_err();
    assert!(
        write_err.contains("quarantine"),
        "write error must report why corrupt file could not be quarantined: {write_err}"
    );
    assert_eq!(
        std::fs::read(&file).unwrap(),
        corrupt_bytes,
        "corrupt file must remain untouched when quarantine fails on write"
    );

    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _ = read(&location, "Linked").unwrap_err();
    assert!(!file.exists(), "once writable, read quarantines the corrupt file");
    assert_eq!(
        std::fs::read(locked.join("window-state.bin.corrupt")).unwrap(),
        corrupt_bytes
    );
}
