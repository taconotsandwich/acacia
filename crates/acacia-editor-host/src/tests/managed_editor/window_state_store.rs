use super::*;

/// The window fields of a window that stores none: an empty value tree.
fn no_fields() -> Vec<u8> {
    acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap()
}

#[test]
fn provider_keys_preserve_foreign_payloads_even_when_instance_ids_match() {
    let directory = tempfile::tempdir().unwrap();
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        ignore_saved_state: false,
        file: directory.path().join("window-state.bin").to_str().unwrap().into(),
    };
    let managed = Entry {
        provider: "CoreClr".into(),
        id: "same".into(),
        declaration: "same".into(),
        type_name: "Fixture:Window".into(),
        payload: vec![42],
    };
    write_entries(&location, std::slice::from_ref(&managed)).unwrap();
    let native = json!({"windows": [{"id": "same", "declarationId": "same", "fields": no_fields(), "title": "Saved", "minSize": [240,120], "maxSize": [null,null], "unsaved": false, "updateInterval": {"secs": 0, "nanos": 100_000_000}}]});
    write(&location, "Rust", &native).unwrap();
    let entries = read_entries(&location).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0], managed);
    assert_eq!(read(&location, "Rust").unwrap(), (native, vec![]));
    write(&location, "Rust", &json!({"windows": []})).unwrap();
    assert_eq!(read_entries(&location).unwrap(), [managed]);
}

#[test]
fn rust_providers_keep_their_own_windows_under_one_instance_id() {
    let directory = tempfile::tempdir().unwrap();
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        ignore_saved_state: false,
        file: directory.path().join("window-state.bin").to_str().unwrap().into(),
    };
    let window = |title: &str| json!({"windows": [{"id": "panel:7", "declarationId": "panel", "fields": no_fields(), "title": title, "minSize": [240,120], "maxSize": [null,null], "unsaved": false, "updateInterval": {"secs": 0, "nanos": 100_000_000}}]});
    write(&location, "Rust", &window("Project")).unwrap();
    write(&location, "Linked", &window("Package")).unwrap();
    assert_eq!(read(&location, "Rust").unwrap(), (window("Project"), vec![]));
    assert_eq!(read(&location, "Linked").unwrap(), (window("Package"), vec![]));
    write(&location, "Linked", &json!({"windows": []})).unwrap();
    assert_eq!(read(&location, "Rust").unwrap(), (window("Project"), vec![]));
    assert_eq!(read(&location, "Linked").unwrap().0, json!({"windows": []}));
}

#[test]
fn invalid_or_unsupported_entries_are_ignored_once_without_loading_their_payload() {
    let directory = tempfile::tempdir().unwrap();
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        ignore_saved_state: false,
        file: directory.path().join("window-state.bin").to_str().unwrap().into(),
    };
    let unsupported = ENTRY_VERSION + 1;
    let mut unknown_entry = b"ARWS".to_vec();
    unknown_entry.extend(unsupported.to_le_bytes());
    let reason = format!("Rust window entry: unsupported version {unsupported}; expected {ENTRY_VERSION}");
    for (payload, reason) in [(vec![1, 2], None), (unknown_entry, Some(reason.as_str()))] {
        write_entries(
            &location,
            &[Entry {
                provider: "Rust".into(),
                id: "window".into(),
                declaration: "window".into(),
                type_name: "Window".into(),
                payload,
            }],
        )
        .unwrap();
        let (state, reports) = read(&location, "Rust").unwrap();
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
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        ignore_saved_state: false,
        file: directory.path().join("window-state.bin").to_str().unwrap().into(),
    };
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
    let mut unsupported_version = valid.clone();
    let next_version = VERSION + 1;
    unsupported_version[4..6].copy_from_slice(&next_version.to_le_bytes());
    let mut unsupported_codec = valid.clone();
    let next_codec = CODEC_VERSION + 1;
    unsupported_codec[6..8].copy_from_slice(&next_codec.to_le_bytes());
    let mut bad_checksum = valid.clone();
    *bad_checksum.last_mut().unwrap() ^= 1;
    for (bytes, error) in [
        (
            unsupported_version,
            format!("Window state: unsupported version {next_version}; expected {VERSION}"),
        ),
        (
            unsupported_codec,
            format!("Window state codec: unsupported version {next_codec}; expected {CODEC_VERSION}"),
        ),
        (bad_checksum, "Window state checksum mismatch".to_owned()),
    ] {
        std::fs::write(&location.file, bytes).unwrap();
        assert_eq!(read_entries(&location).unwrap_err(), error);
    }
}

#[test]
fn a_failed_pending_write_preserves_the_previous_foreign_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        file: directory.path().join("window-state.bin").to_str().unwrap().into(),
        ignore_saved_state: false,
    };
    let managed = Entry {
        provider: "CoreClr".into(),
        id: "window".into(),
        declaration: "window".into(),
        type_name: "Window".into(),
        payload: vec![42],
    };
    write_entries(&location, &[managed]).unwrap();
    let before = std::fs::read(&location.file).unwrap();
    std::fs::create_dir(format!("{}.pending", location.file)).unwrap();
    assert!(write(&location, "Rust", &json!({"windows": []})).is_err());
    assert_eq!(std::fs::read(&location.file).unwrap(), before);
}

#[test]
fn corrupt_rust_entry_metadata_is_ignored_before_it_reaches_plugin_startup() {
    let directory = tempfile::tempdir().unwrap();
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        file: directory.path().join("window-state.bin").to_str().unwrap().into(),
        ignore_saved_state: false,
    };
    let mut payload = b"ARWS".to_vec();
    payload.extend(ENTRY_VERSION.to_le_bytes());
    blob(&mut payload, &no_fields()).unwrap();
    blob(&mut payload, br#"{"id":"window","declarationId":"window"}"#).unwrap();
    write_entries(
        &location,
        &[Entry {
            provider: "Rust".into(),
            id: "window".into(),
            declaration: "window".into(),
            type_name: "Window".into(),
            payload,
        }],
    )
    .unwrap();
    let (state, reports) = read(&location, "Rust").unwrap();
    assert_eq!(state, json!({"windows": []}));
    assert_eq!(reports.len(), 1);
}

#[test]
fn validate_rejects_zero_window_instance_suffix_and_accepts_positive() {
    let zero = Entry {
        provider: "Rust".into(),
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
    let location = EditorWindowStateLocation {
        project_identity: String::new(),
        ignore_saved_state: false,
        file: directory.path().join("window-state.bin").to_str().unwrap().into(),
    };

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
