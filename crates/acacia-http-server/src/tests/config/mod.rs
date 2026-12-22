use acacia_app::engine::{LaunchKey, LaunchValuesState};

use super::*;

fn listening_on(value: &str) -> LaunchValues {
    let mut values = LaunchValues::default();
    LaunchValuesState::of_mut(&mut values).set(LaunchKey::new("http.listen").expect("a valid key"), value);
    values
}

#[test]
fn from_launch_without_the_key_is_the_default() {
    let mut values = LaunchValues::default();
    LaunchValuesState::of_mut(&mut values).set(LaunchKey::new("net.listen").expect("a valid key"), "127.0.0.1:1");

    let options = HttpServerOptions::from_launch(&values).expect("no key is not an error");

    assert_eq!(options.bind_addr, HttpServerOptions::default().bind_addr);
}

#[test]
fn from_launch_reads_one_address_and_keeps_the_other_defaults() {
    for address in ["127.0.0.1:0", "192.0.2.7:8443", "[::1]:9000", "[::]:0"] {
        let options = HttpServerOptions::from_launch(&listening_on(address)).expect("a valid address");

        assert_eq!(options.bind_addr.to_string(), address);
        let default = HttpServerOptions::default();
        assert_eq!(options.shutdown_grace, default.shutdown_grace);
        assert_eq!(options.limits.max_connections, default.limits.max_connections);
    }
}

#[test]
fn from_launch_refuses_any_other_text_without_repeating_it() {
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
        let error = HttpServerOptions::from_launch(&listening_on(value)).expect_err(value);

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
