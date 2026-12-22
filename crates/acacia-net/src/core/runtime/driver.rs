use std::collections::HashMap;
use std::sync::Arc;

use flume::Receiver;

use crate::core::transport::EndpointFactory;

use super::{NetCommand, NetDriver, RuntimeShared};

mod inbound;
mod link;
mod pump;
mod session;

pub(super) use link::SimulatedLink;

impl NetDriver {
    pub(crate) fn new(factory: EndpointFactory, cmd_rx: Receiver<NetCommand>, shared: Arc<RuntimeShared>) -> Self {
        Self {
            factory,
            transport: None,
            link: None,
            eng_to_tport: HashMap::new(),
            tport_to_eng: HashMap::new(),
            cmd_rx,
            shared,
            active_generation: None,
            client_authority_conn: None,
            pending_client_connected: None,
            pending_connects: std::collections::HashSet::new(),
            cancelled_connects: HashMap::new(),
        }
    }
}
