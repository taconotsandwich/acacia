//! `InterpolationPlugin` — wires the interpolation module into an `App`.
//!
//! Usage:
//!
//! ```ignore
//! let net = NetPlugin::new()
//!     .transport(TransportChoice::QuicClient)
//!     .same_thread();
//! // Client needs to receive the replication wire type so the
//! // interpolation ingest can drain it.
//! net.recv::<acacia_net::replication::ReplicationMessage>(ChannelKind::ReliableOrdered);
//!
//! let interp = InterpolationPlugin::new();
//! interp.interpolate::<RemoteTransform>();
//!
//! app.add_plugin(net);
//! app.add_plugin(interp);
//! ```
//!
//! `interpolate::<T>` must be called BEFORE `add_plugin(interp)`. The
//! type `T` must implement:
//!
//! - [`acacia_ecs::Component`] (so the apply pass can write it).
//! - [`acacia_net::replication::Replicated`] (so the bincode wire
//!   format and the wire id are known).
//! - [`crate::interpolation::Interpolated`] (the opt-in smoothing
//!   trait).

use std::marker::PhantomData;
use std::sync::Mutex;

use acacia_app::{App, Plugin};
use acacia_core::Entity;
use acacia_ecs::{Component, Phase};

use crate::interpolation::buffer::{SamplingParams, SnapshotBuffer};
use crate::interpolation::config::{InterpolationConfig, RenderClock};
use crate::interpolation::interpolate::Interpolated;
use crate::interpolation::registry::{
    ApplySampleFn, ForgetEntityFn, IngestFullFn, InterpolatedTypeRecord, InterpolationRegistry,
};
use crate::interpolation::systems::{
    net_interp_apply, net_interp_handle_disconnect, net_interp_ingest, register_net_interp_marker,
    NET_INTERP_SET,
};
use crate::replication::plugin::Replicated;

/// Plugin builder. Add via `app.add_plugin(plugin)` after `NetPlugin`.
///
/// Default [`InterpolationConfig`] is the spec defaults (`delay = 1`,
/// `cap = 6`). Override via [`Self::config`].
pub struct InterpolationPlugin {
    config: InterpolationConfig,
    types: Mutex<Vec<InterpolatedTypeRecord>>,
    /// Pending [`SnapshotBuffer`] inserters. Each one captures a
    /// concrete `T` and installs the resource on `build`.
    buffer_installers: Mutex<Vec<Box<dyn FnOnce(&mut App) + Send>>>,
}

impl InterpolationPlugin {
    /// Construct with spec-default tuning. Use [`Self::config`] or
    /// [`Self::interpolate`] to adjust before `add_plugin`.
    pub fn new() -> Self {
        Self {
            config: InterpolationConfig::default_const(),
            types: Mutex::new(Vec::new()),
            buffer_installers: Mutex::new(Vec::new()),
        }
    }

    /// Override the [`InterpolationConfig`]. Call before `add_plugin`.
    pub fn config(mut self, cfg: InterpolationConfig) -> Self {
        self.config = cfg;
        self
    }

    /// Register a component type `T` for interpolation. Must be
    /// called once per type, *before* `app.add_plugin(plugin)`.
    pub fn interpolate<T>(&self) -> &Self
    where
        T: Component + Replicated + Interpolated + Clone,
    {
        let rec = build_record::<T>();
        self.types
            .lock()
            .expect("InterpolationPlugin types poisoned")
            .push(rec);
        self.buffer_installers
            .lock()
            .expect("InterpolationPlugin buffer poisoned")
            .push(Box::new(|app: &mut App| {
                app.add_resource(SnapshotBuffer::<T>::new());
            }));
        self
    }
}

impl Default for InterpolationPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for InterpolationPlugin {
    fn build(&self, app: &mut App) {
        // Resources: config + clock + registry. Install before any
        // type-specific buffers so the ingest closures, which assume
        // the buffer exists when they run, are safe even on the
        // very first frame.
        app.add_resource(self.config);
        app.add_resource(RenderClock::new());
        let mut registry = InterpolationRegistry::new();
        let types: Vec<InterpolatedTypeRecord> = self
            .types
            .lock()
            .expect("InterpolationPlugin types poisoned")
            .drain(..)
            .collect();
        for rec in types {
            registry.insert(rec);
        }
        app.add_resource(registry);

        // Type-specific buffer resources.
        let installers: Vec<Box<dyn FnOnce(&mut App) + Send>> = self
            .buffer_installers
            .lock()
            .expect("InterpolationPlugin buffer poisoned")
            .drain(..)
            .collect();
        for inst in installers {
            inst(app);
        }

        // Systems. Ingest first (drains inbox -> buffers), then apply
        // (buffers -> components). Both are exclusive; insertion
        // order is what acacia-ecs honours today for exclusive
        // systems within a phase.
        app.add_exclusive_system(Phase::Update, net_interp_ingest);
        app.add_exclusive_system(Phase::Update, net_interp_apply);

        // EarlyUpdate: disconnect listener resets the render clock so
        // a reconnect starts from tick=0 again.
        app.add_exclusive_system(Phase::EarlyUpdate, net_interp_handle_disconnect);

        // Register the named system set marker.
        register_net_interp_marker(app);

        // Declare the (currently no-op) ordering relative to net_drain
        // so the day exclusive systems honour set ordering, the
        // canonical edge already exists. Today the actual ordering is
        // phase-derived (EarlyUpdate -> Update).
        app.schedule
            .configure_set_order(Phase::Update, "net_drain", NET_INTERP_SET);
    }
}

// ---------------------------------------------------------------------------
// Internal: build a type-erased InterpolatedTypeRecord from a concrete T.
// ---------------------------------------------------------------------------

fn build_record<T>() -> InterpolatedTypeRecord
where
    T: Component + Replicated + Interpolated + Clone,
{
    let wire_id = T::wire_id();
    let type_name = T::wire_type_name();

    // ingest_full: decode `bytes` into a fresh `T`, push into the per-
    // type SnapshotBuffer<T>.
    let ingest_full: IngestFullFn =
        std::sync::Arc::new(|world: &mut acacia_ecs::World, entity, tick, bytes| {
            let value: T = T::decode_full(bytes).map_err(|e| {
                format!("interpolation ingest_full({}): {}", T::wire_type_name(), e)
            })?;
            let Some(buf) = world.get_resource_mut::<SnapshotBuffer<T>>() else {
                return Err(format!(
                    "interpolation ingest_full({}): SnapshotBuffer not installed",
                    T::wire_type_name()
                ));
            };
            buf.push(entity, tick, value);
            Ok(())
        });

    // apply_sample: iterate every entity in the buffer, sample the
    // smoothed value, write it onto the component slot.
    let apply_sample: ApplySampleFn = std::sync::Arc::new(
        |world: &mut acacia_ecs::World, render_tick, extrapolation_cap| {
            // Snapshot entity list + sampled values without holding a
            // borrow on the buffer (so we can mutate world afterward).
            let samples: Vec<(Entity, T)> = {
                let Some(buf) = world.get_resource::<SnapshotBuffer<T>>() else {
                    return 0;
                };
                let entities: Vec<Entity> = buf.entities().collect();
                entities
                    .into_iter()
                    .filter_map(|e| {
                        buf.sample(
                            e,
                            SamplingParams {
                                render_tick,
                                extrapolation_cap,
                            },
                        )
                        .map(|v| (e, v))
                    })
                    .collect()
            };

            let mut written = 0usize;
            for (entity, value) in samples {
                if !world.is_alive(entity) {
                    continue;
                }
                world.insert(entity, value);
                written += 1;
            }
            written
        },
    );

    // forget_entity: drop the per-entity slot in the buffer. Used by
    // explicit cleanup paths.
    let forget_entity: ForgetEntityFn =
        std::sync::Arc::new(|world: &mut acacia_ecs::World, entity| {
            if let Some(buf) = world.get_resource_mut::<SnapshotBuffer<T>>() {
                buf.remove(entity);
            }
        });

    let _ = PhantomData::<T>;
    InterpolatedTypeRecord {
        wire_id,
        type_name,
        ingest_full,
        apply_sample,
        forget_entity,
    }
}
