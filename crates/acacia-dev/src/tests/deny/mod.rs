
use super::*;

#[test]
fn unavailable_message_pins_the_install_command() {
    let message = unavailable_message();
    assert_eq!(
        message,
        "cargo deny is required; install it with \
             `cargo install --locked cargo-deny@0.20.2`"
    );
    assert!(message.contains(INSTALL_HINT));
}

#[test]
fn subcommand_name_is_deny() {
    assert_eq!(CARGO_SUBCOMMAND, "deny");
}
