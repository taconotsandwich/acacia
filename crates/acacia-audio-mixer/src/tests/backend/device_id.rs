use super::*;

/// Serves ASIO from a host that cpal knows by another name.
fn asio_under_another_name(backend: AudioBackend) -> Option<cpal::HostId> {
    (backend == AudioBackend::Asio).then(|| cpal::default_host().id())
}

#[test]
fn ids_of_a_host_cpal_names_otherwise_keep_the_engine_prefix() {
    let host = cpal::default_host().id();
    assert_ne!(host.name(), crate::engine::backend_id(AudioBackend::Asio));
    for name in ["Focusrite USB ASIO", "name: with: colons", ""] {
        let id = format!("asio:{name}");
        let parsed = parse_with(&id, asio_under_another_name).unwrap();
        assert_eq!((parsed.host(), parsed.id()), (host, name));
        assert_eq!(format_with(&parsed, asio_under_another_name), id);
    }
    let cpal_spelling = format!("{}:device", host.name());
    let error = parse_with(&cpal_spelling, asio_under_another_name).unwrap_err();
    assert_eq!(error.kind(), cpal::ErrorKind::UnsupportedOperation);
}

#[test]
fn ids_of_every_compiled_backend_round_trip() {
    let mut compiled = 0;
    for &backend in AudioBackend::ALL {
        let id = format!("{}:hw:0,0", crate::engine::backend_id(backend));
        match crate::engine::backend_host_id(backend) {
            Some(host) => {
                compiled += 1;
                let parsed = parse(&id).unwrap();
                assert_eq!((parsed.host(), parsed.id()), (host, "hw:0,0"));
                assert_eq!(super::format(&parsed), id);
            }
            None => assert_eq!(parse(&id).unwrap_err().kind(), cpal::ErrorKind::UnsupportedOperation),
        }
    }
    assert!(compiled > 0);
}

#[test]
fn ids_without_an_engine_backend_are_rejected() {
    for (id, kind) in [
        ("default", cpal::ErrorKind::InvalidInput),
        ("", cpal::ErrorKind::InvalidInput),
        ("custom:Focusrite USB ASIO", cpal::ErrorKind::UnsupportedOperation),
        ("unknown:device", cpal::ErrorKind::UnsupportedOperation),
    ] {
        assert_eq!(parse(id).unwrap_err().kind(), kind, "{id:?}");
    }
}
