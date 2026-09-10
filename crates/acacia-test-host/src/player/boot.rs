use acacia_ecs::{Name, World};
use acacia_scripting_core::PendingScriptFields;
use acacia_test::native;

pub(super) use crate::runtime_host::fixtures::{
    aliases, boot_failure as failure, managed_host_loaded, managed_tests, preflight,
};

pub(super) fn append_driver(world: &mut World) {
    PendingScriptFields::register(world);
    let driver = world.spawn();
    world.assign_id(driver);
    world.add_component(driver, Name("AcaciaTestDriver".into()));
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        native::NATIVE_TEST_DRIVER_NAME.into(),
        acacia_scripting_core::field_tlv::encode_fields(&[]),
    );
    world.add_component(driver, pending);
}
