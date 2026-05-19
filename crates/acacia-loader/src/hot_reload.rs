use acacia_core::AssetId;
use acacia_ecs::{Command, Commands, World};

use crate::server::AssetServer;

// ---------------------------------------------------------------------------
// HotReloadEvent
// ---------------------------------------------------------------------------

/// An external signal that an asset's source has changed and should be reloaded.
#[derive(Debug, Clone)]
pub struct HotReloadRequest {
    pub asset_id: AssetId,
    pub new_bytes: Vec<u8>,
}

// ---------------------------------------------------------------------------
// hot_reload_system
// ---------------------------------------------------------------------------

/// System that processes hot-reload requests. Call `AssetServer::request_reload`
/// to queue a reload, then this system picks them up during `EarlyUpdate`.
pub fn hot_reload_system(server: acacia_ecs::Res<AssetServer>, mut commands: Commands) {
    let reloads = server.drain_reload_requests();
    if !reloads.is_empty() {
        commands.add(ProcessReloadsCommand { reloads });
    }
}

struct ProcessReloadsCommand {
    reloads: Vec<HotReloadRequest>,
}

impl Command for ProcessReloadsCommand {
    fn apply(self: Box<Self>, world: &mut World) {
        let server = world
            .resources()
            .get::<AssetServer>()
            .expect("AssetServer resource not found");
        for reload in &self.reloads {
            // Perform the actual reload: decode bytes and swap in new data.
            // If the asset isn't tracked or the reload fails, we skip silently.
            let _ = server.perform_reload(reload.asset_id, &reload.new_bytes);
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_reload_request_creation() {
        let req = HotReloadRequest {
            asset_id: AssetId::new(),
            new_bytes: b"new data".to_vec(),
        };
        assert!(!req.new_bytes.is_empty());
    }
}
