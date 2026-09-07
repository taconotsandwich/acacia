use super::*;

#[test]
fn unavailable_message_pins_the_install_command() {
    let message = unavailable_message();
    assert_eq!(
        message,
        "cargo machete is required; install it with \
             `cargo install --locked cargo-machete@0.9.2`"
    );
    assert!(message.contains(INSTALL_HINT));
}

#[test]
fn command_rejects_arguments_before_probing() {
    assert_eq!(
        machete(vec!["unexpected".to_string()]),
        Err("usage: just check machete".to_string())
    );
}
