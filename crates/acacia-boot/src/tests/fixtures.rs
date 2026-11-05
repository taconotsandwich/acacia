use alloc::vec::Vec;

use acacia_binary::Table;
use acacia_script_rs::{ScriptCtx, Update, script};

pub(super) use crate::test_fixtures::{content_image, runtime_manifest};
use crate::test_fixtures::{
    empty_content_image, node_bytes as fixture_node_bytes, scripted_content_image,
};
use crate::{Host, native_script_registry};

// The derive names a script `<crate>::<TypeIdent>`, so the authored name in the
// fixture node is spelled the same way rather than copied by hand.
pub(super) const SCRIPT_NAME: &str = concat!(env!("CARGO_CRATE_NAME"), "::Counter");

// A real linked script: the `#[script]` attribute registers it into this test
// binary's record slice, which is the same slice a booted host walks.
#[script]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Counter {
    pub ticks: u32,
    pub last_delta: f32,
    pub elapsed: f64,
}

impl Update for Counter {
    fn update(&mut self, ctx: &mut ScriptCtx) {
        self.ticks += 1;
        self.last_delta = ctx.delta_time();
        self.elapsed = ctx.elapsed();
    }
}

pub(super) fn node_bytes(script_name: Option<&str>) -> Vec<u8> {
    fixture_node_bytes(script_name.map(|name| (name, Table::new())))
}

pub(super) fn scripted_image() -> Vec<u8> {
    scripted_content_image(SCRIPT_NAME, Table::new())
}

pub(super) fn empty_image() -> Vec<u8> {
    empty_content_image()
}

pub(super) fn counter(host: &Host) -> Counter {
    let registry = native_script_registry(host.app()).expect("script registry should be installed");
    let entry = registry
        .iter()
        .find(|entry| entry.name().as_str() == SCRIPT_NAME)
        .expect("counter script should be registered");
    let component = entry
        .component_type_id()
        .expect("counter column should be registered");
    let loaded = host
        .app()
        .world
        .resource::<acacia_node::LoadedNodeRegistry>();
    let entity = loaded
        .loaded_nodes()
        .values()
        .next()
        .expect("startup node should be loaded")
        .root_entities[0];
    let ptr = host
        .app()
        .world
        .get_component_ptr_by_id(entity, component)
        .expect("counter should be attached");
    // SAFETY: the component id comes from the Counter script's own record.
    unsafe { *ptr.cast::<Counter>() }
}
