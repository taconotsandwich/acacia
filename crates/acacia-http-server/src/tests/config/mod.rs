use acacia_app::engine::{LaunchKey, LaunchValuesState};

use super::*;

fn listening_on(value: &str) -> LaunchValues {
    let mut values = LaunchValues::default();
    LaunchValuesState::of_mut(&mut values).set(LaunchKey::new("http.listen").expect("a valid key"), value);
    values
}

#[test]
fn launch_address_without_the_key_is_none() {
    let mut values = LaunchValues::default();
    LaunchValuesState::of_mut(&mut values).set(LaunchKey::new("net.listen").expect("a valid key"), "127.0.0.1:1");

    assert_eq!(launch_address(&values).expect("no key is not an error"), None);
}

#[test]
fn launch_address_reads_one_address() {
    for address in ["127.0.0.1:0", "192.0.2.7:8443", "[::1]:9000", "[::]:0"] {
        let read = launch_address(&listening_on(address)).expect("a valid address");

        assert_eq!(read.expect("the key is set").to_string(), address);
    }
}

#[test]
fn launch_address_refuses_any_other_text_without_repeating_it() {
    for value in [
        "",
        "8080",
        "127.0.0.1",
        "localhost:8080",
        "::1:8080",
        "[::1]",
        " 127.0.0.1:8080",
        "127.0.0.1:65536",
        "127.0.0.1:1,127.0.0.1:2",
        "s3cr3t-t0k3n",
    ] {
        let error = launch_address(&listening_on(value)).expect_err(value);

        assert!(
            matches!(error, HttpServerError::InvalidConfig(_)),
            "{value:?}: {error:?}"
        );
        assert_eq!(
            error.to_string(),
            "invalid HTTP server configuration: launch key `http.listen` needs one `<ip>:<port>` address, such as \
             `127.0.0.1:0` or `[::1]:8080`"
        );
    }
}
