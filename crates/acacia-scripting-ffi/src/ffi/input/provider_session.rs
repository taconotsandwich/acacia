use super::provider_state::Shared;
use acacia_input::{DeviceId, InputResolution, InputUser, MapId, ProviderActionEvent};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

pub(super) type PanelCallback = unsafe extern "C" fn(u64, i32) -> u8;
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
    pub reported: HashMap<InputUser, (Vec<DeviceId>, Vec<MapId>)>,
}
