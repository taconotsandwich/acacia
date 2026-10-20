use super::*;

#[test]
fn provider_keys_preserve_foreign_payloads_even_when_instance_ids_match() {
    let directory = tempfile::tempdir().unwrap();
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        ignore_saved_state: false,
        file: directory
            .path()
            .join("window-state.bin")
            .to_str()
            .unwrap()
            .into(),
    };
    let managed = Entry {
        provider: "CoreClr".into(),
        id: "same".into(),
        declaration: "same".into(),
        type_name: "Fixture:Window".into(),
        payload: vec![42],
    };
    write_entries(&location, std::slice::from_ref(&managed)).unwrap();
    let native = json!({"windows": [{"id": "same", "declarationId": "same", "fields": b"ARWF\x01\x00\x00\x00\x00\x00".to_vec(), "title": "Saved", "minSize": [240,120], "maxSize": [null,null], "unsaved": false, "updateInterval": {"secs": 0, "nanos": 100_000_000}}]});
    write(&location, &native).unwrap();
    let entries = read_entries(&location).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0], managed);
    assert_eq!(read(&location).unwrap(), (native, vec![]));
    write(&location, &json!({"windows": []})).unwrap();
    assert_eq!(read_entries(&location).unwrap(), [managed]);
}

#[test]
fn invalid_or_old_entries_are_ignored_once_without_loading_their_payload() {
    let directory = tempfile::tempdir().unwrap();
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        ignore_saved_state: false,
        file: directory
            .path()
            .join("window-state.bin")
            .to_str()
            .unwrap()
            .into(),
    };
    for payload in [vec![1, 2], b"ARWS\x00\x00".to_vec()] {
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
        let (state, reports) = read(&location).unwrap();
        assert_eq!(state, json!({"windows": []}));
        assert_eq!(reports.len(), 1);
    }
}

#[test]
fn checksum_project_identity_and_file_version_are_checked_before_entries() {
    let directory = tempfile::tempdir().unwrap();
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        ignore_saved_state: false,
        file: directory
            .path()
            .join("window-state.bin")
            .to_str()
            .unwrap()
            .into(),
    };
    write_entries(&location, &[]).unwrap();
    let valid = std::fs::read(&location.file).unwrap();
    assert!(read_entries(&EditorWindowStateLocation {
        project_identity: "other".into(),
        ..location.clone()
    })
    .unwrap_err()
    .contains("another project"));
    for index in [4, valid.len() - 1] {
        let mut bytes = valid.clone();
        bytes[index] ^= 1;
        std::fs::write(&location.file, bytes).unwrap();
        assert!(read_entries(&location).is_err());
    }
}

#[test]
fn a_failed_pending_write_preserves_the_previous_foreign_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        file: directory
            .path()
            .join("window-state.bin")
            .to_str()
            .unwrap()
            .into(),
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
    assert!(write(&location, &json!({"windows": []})).is_err());
    assert_eq!(std::fs::read(&location.file).unwrap(), before);
}

#[test]
fn corrupt_rust_entry_metadata_is_ignored_before_it_reaches_plugin_startup() {
    let directory = tempfile::tempdir().unwrap();
    let location = EditorWindowStateLocation {
        project_identity: "project".into(),
        file: directory
            .path()
            .join("window-state.bin")
            .to_str()
            .unwrap()
            .into(),
        ignore_saved_state: false,
    };
    let mut payload = b"ARWS\x01\x00".to_vec();
    blob(&mut payload, b"ARWF\x01\x00\x00\x00\x00\x00").unwrap();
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
    let (state, reports) = read(&location).unwrap();
    assert_eq!(state, json!({"windows": []}));
    assert_eq!(reports.len(), 1);
}
