use std::collections::HashMap;

use acacia_ecs::Entity;
use acacia_net::{
    interest::{NetworkInterestExt, NetworkRelevancy},
    network_methods,
    replication::NetworkScriptExt,
    rpc::{ScriptRpcContext, ScriptRpcPhase},
    ConnectionId, NetworkSession,
};
use acacia_script_rs::{script, AssetHandle, NodeAsset, ScriptCtx, SpawnOptions};

#[script(network_contract = "Acacia.Conformance.Actor")]
#[derive(Clone, Default)]
#[allow(non_snake_case)]
struct ConformanceActor {
    #[replicated(predict, interpolate)]
    Position: f32,
    #[replicated]
    Health: i32,
    #[replicated]
    Moves: u32,
    #[replicated]
    Transfers: u32,
    #[replicated]
    Observer: bool,
    #[replicated]
    Observed: u32,
}

#[network_methods]
impl ConformanceActor {
    #[server_rpc(name = "Move", predict)]
    fn move_to(&mut self, _cx: &mut ScriptCtx<'_>, context: ScriptRpcContext, position: f32) {
        self.Position = if context.phase == ScriptRpcPhase::Authority {
            self.Moves += 1;
            position.clamp(-100.0, 100.0)
        } else {
            position
        };
    }

    #[server_rpc(name = "Retire")]
    fn retire(&mut self, cx: &mut ScriptCtx<'_>) {
        cx.destroy(cx.entity());
    }

    #[server_rpc(name = "AdvertiseObserver")]
    fn advertise_observer(&mut self, _cx: &mut ScriptCtx<'_>) {
        self.Observer = true;
    }

    #[server_rpc(name = "ReportObservation")]
    fn report_observation(&mut self, _cx: &mut ScriptCtx<'_>, stage: u32) {
        assert!((1..=5).contains(&stage), "observation stage");
        self.Observed = self.Observed.max(stage);
    }

    #[server_rpc(name = "SetHidden")]
    fn set_hidden(&mut self, cx: &mut ScriptCtx<'_>, hidden: bool) {
        let entity = cx.entity();
        let rule = if hidden {
            NetworkRelevancy::OwnerOnly
        } else {
            NetworkRelevancy::AlwaysRelevant
        };
        cx.network_interest()
            .expect("authoritative interest controls")
            .set_entity_interest(entity, Default::default(), rule)
            .expect("actor visibility");
    }

    #[server_rpc(name = "HandOff")]
    fn hand_off(&mut self, cx: &mut ScriptCtx<'_>, context: ScriptRpcContext, target: u64) {
        let peer = ConnectionId(target);
        assert_ne!(peer, context.sender, "hand-off requires another client");
        assert!(
            cx.resource::<NetworkSession>()
                .expect("network session")
                .connections()
                .contains(&peer),
            "hand-off requires a connected client"
        );
        cx.set_network_owner(cx.entity(), Some(peer))
            .expect("transfer actor");
        self.Transfers += 1;
    }
}

#[derive(Clone, Default)]
pub(super) struct Gameplay {
    asset: Option<AssetHandle<NodeAsset>>,
    actors: HashMap<ConnectionId, Entity>,
}

impl Gameplay {
    pub(super) fn update(&mut self, cx: &mut ScriptCtx<'_>) {
        let peers = cx
            .resource::<NetworkSession>()
            .expect("network session")
            .connections();
        let removed = self
            .actors
            .iter()
            .filter(|(peer, entity)| !peers.contains(peer) || !cx.is_alive(**entity))
            .map(|(peer, entity)| (*peer, *entity))
            .collect::<Vec<_>>();
        for (peer, entity) in removed {
            if cx.is_alive(entity) {
                cx.destroy(entity);
            }
            self.actors.remove(&peer);
        }
        if self.asset.is_none() {
            self.asset = Some(
                cx.load_asset::<NodeAsset>("project://assets/nodes/actor.acacia")
                    .expect("actor asset"),
            );
        }
        let asset = self.asset.as_ref().unwrap();
        if !asset.is_loaded() {
            return;
        }
        for peer in peers {
            if self.actors.contains_key(&peer) || !cx.network_peer_ready(peer) {
                continue;
            }
            let actor = cx
                .spawn_node(asset, SpawnOptions::default())
                .expect("spawn actor");
            cx.set_network_owner(actor, Some(peer))
                .expect("assign actor");
            cx.network_interest()
                .expect("authoritative interest controls")
                .set_entity_interest(actor, Default::default(), NetworkRelevancy::AlwaysRelevant)
                .expect("publish actor");
            self.actors.insert(peer, actor);
        }
    }
}
