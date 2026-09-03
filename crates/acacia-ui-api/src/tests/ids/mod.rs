//! What an authored name derives, wherever it is written.

use crate::ids::{UiActionId, UiBindingId};

#[test]
fn an_authored_name_derives_one_identity_for_every_surface() {
    assert_eq!(UiBindingId::from_name(""), UiBindingId::ZERO);
    assert_eq!(UiBindingId::from_name("score").get(), 0xd22f_9095);
    assert_ne!(
        UiBindingId::from_name("score"),
        UiBindingId::from_name("health")
    );
    assert_eq!(
        UiBindingId::from_name("play").get(),
        UiActionId::from_name("play").get(),
        "one statement of how a name becomes a number, whatever it names"
    );
}
