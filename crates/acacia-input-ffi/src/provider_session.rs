use super::provider_state::Shared;
use acacia_input::{InputDeviceId, InputResolution, InputUser, MapId, ProviderActionEvent};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

/// Opens the binding panel for a context and user index, and reports whether
/// it opened. It is a safe function pointer: managed code passes a static
/// unmanaged-callable method that accepts any arguments, and closes every
/// context before that code unloads; Rust calls it only while its context is
/// open.
pub(super) type PanelCallback = extern "C" fn(u64, i32) -> u8;
pub(super) type SharedSession = Arc<Mutex<SessionState>>;

pub(super) struct PanelLease(pub SharedSession);

impl Drop for PanelLease {
    fn drop(&mut self) {
        super::provider_state::lock(&self.0).panel_prepared = false;
    }
}

pub(super) struct Session {
    pub devices: HashMap<u32, Shared>,
    pub state: SharedSession,
}

#[derive(Default)]
pub(super) struct SessionState {
    pub closed: bool,
    pub panel_prepared: bool,
    pub resolution: InputResolution,
    pub panel: Option<PanelCallback>,
    pub actions: Vec<ProviderActionEvent>,
    pub maps: VecDeque<(InputUser, Vec<MapId>)>,
    pub reported: HashMap<InputUser, (Vec<InputDeviceId>, Vec<MapId>)>,
}
