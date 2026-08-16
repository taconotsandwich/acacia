use crate::core::plugin::NetPlugin;

/// Canonical networking plugin group. Adds the feature-gated modules to an
/// `App` and lets their named system-set ordering edges define the runtime
/// order.
///
/// W6 INTEGRATION NOTE: this group is the canonical entry point for users
/// who want all modules wired correctly. The add order below mirrors the
/// conceptual data flow, but correctness comes from each module's
/// `configure_set_order` calls rather than relying on insertion order. The
/// conceptual order is:
///
/// ```text
///   1. NetPlugin                  // net_drain (EarlyUpdate), net_flush (LateUpdate)
///   2. AuthorityPlugin   (opt)    // net_validate (LateUpdate) -- before net_sync
///   3. InterestPlugin    (opt)    // net_interest (LateUpdate) -- before net_sync
///   4. ReplicationPlugin (opt)    // net_sync (LateUpdate) on server; net_apply
///                                 // (Update) on client; ReplicationApplied fan-out
///   5. InterpolationPlugin (opt)  // net_interp (Update) -- after net_apply, reads
///                                 // ReplicationApplied
///   6. RpcPlugin           (opt)  // rpc dispatch (Update) -- after net_drain
/// ```
///
/// Within `LateUpdate`, set ordering yields: `net_validate -> net_interest ->
/// net_sync -> net_flush` (server) or `net_send_acks -> net_flush`
/// (client). Within `Update`: `net_apply_client -> net_interp_ingest ->
/// net_interp_apply -> rpc_dispatch`.
///
/// Prediction (and its `PredictionReplicationBridge<S>`) is not included
/// because its generic parameters do not fit a uniform group; add
/// `PredictionPlugin::<S>::new(...)` and any bridge plugin directly after
/// this group.
///
/// Usage:
///
/// ```ignore
/// let net = NetPlugin::new().transport(...).same_thread();
/// let rep = ReplicationPlugin::server(&net);
/// rep.replicate::<Health>();
/// app.add_plugins(acacia_net::AllPlugins {
///     net,
///     authority: Some(AuthorityPlugin::new()),
///     interest: Some(InterestPlugin::new(tracker)),
///     replication: Some(rep),
///     interpolation: None,  // server-side example
///     rpc: Some(RpcPlugin::new()),
/// });
/// ```
///
/// Exclusive systems honor the named set ordering declared by each module, so
/// this group is a convenience wrapper for the canonical full stack.
pub struct AllPlugins {
    pub net: NetPlugin,
    #[cfg(feature = "authority")]
    pub authority: Option<crate::authority::AuthorityPlugin>,
    #[cfg(feature = "interest")]
    pub interest: Option<crate::interest::InterestPlugin>,
    #[cfg(feature = "replication")]
    pub replication: Option<crate::replication::ReplicationPlugin>,
    #[cfg(feature = "interpolation")]
    pub interpolation: Option<crate::interpolation::InterpolationPlugin>,
    #[cfg(feature = "rpc")]
    pub rpc: Option<crate::rpc::RpcPlugin>,
}

impl acacia_app::PluginGroup for AllPlugins {
    fn build(self, app: &mut acacia_app::App) {
        // 1. Core first: net_drain (EarlyUpdate) + net_flush (LateUpdate)
        //    marker sets and the NetworkSession resource.
        app.add_plugin(self.net);

        // 2-4. Authority -> Interest -> Replication. Each plugin also
        // declares named set-ordering edges for the LateUpdate pipeline:
        // validate -> interest filter -> sync.
        #[cfg(feature = "authority")]
        if let Some(p) = self.authority {
            app.add_plugin(p);
        }
        #[cfg(feature = "interest")]
        if let Some(p) = self.interest {
            app.add_plugin(p);
        }
        #[cfg(feature = "replication")]
        if let Some(p) = self.replication {
            app.add_plugin(p);
        }
        // 5. Interpolation after Replication: the client-side apply
        // path runs in Update and the interpolation ingest also runs
        // in Update. Inserting interpolation after replication keeps
        // the canonical Update-phase order (replication apply ->
        // ReplicationApplied fan-out -> interpolation ingest -> apply).
        #[cfg(feature = "interpolation")]
        if let Some(p) = self.interpolation {
            app.add_plugin(p);
        }
        // 6. RPC last in the Update-phase chain: RPC dispatch runs in
        // Update and uses `NetworkSession::send` / `NetInbox<T>` for typed RPC
        // messages. Putting it after interpolation means that any
        // RPC that calls into "the smoothed transform" sees the
        // post-interpolation value.
        #[cfg(feature = "rpc")]
        if let Some(p) = self.rpc {
            app.add_plugin(p);
        }
    }
}
