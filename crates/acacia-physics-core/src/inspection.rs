//! Shared runtime inspection provider, metrics, and world hooks (`"acacia.physics"` domain).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_binary::typed_payload;
use acacia_ecs::{Resource, World};
use acacia_inspection::{InspectionProvider, InspectionRecord, identity};
#[cfg(not(target_arch = "wasm32"))]
use acacia_inspection::{InspectionProviderFactory, LINKED_INSPECTION_PROVIDERS};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

/// Inspection domain registered across 2D and 3D physics simulations.
pub const PHYSICS_INSPECTION_DOMAIN: &str = "acacia.physics";

/// Typed-payload schema tag for [`PhysicsInspection`].
pub const PHYSICS_INSPECTION_PAYLOAD: &str = "acacia.physics.inspection.summary";

/// Physics pipeline dimension tracked inside [`PhysicsInspectionState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsDimension {
    Dim2,
    Dim3,
}

/// FixedUpdate physics phase measured by [`PhysicsPhaseGuard`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsPhase {
    Cleanup,
    Sync,
    Solve,
    Writeback,
    Publish,
}

/// Step execution counters and per-phase microsecond timings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicsStepStats {
    pub steps: u64,
    pub cleanup_us: u64,
    pub sync_us: u64,
    pub solve_us: u64,
    pub writeback_us: u64,
    pub publish_us: u64,
    pub total_us: u64,
}

/// Per-world body, collider, and joint counts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicsWorldSummary {
    pub world_id: u32,
    pub active_bodies: u64,
    pub sleeping_bodies: u64,
    pub total_bodies: u64,
    pub colliders: u64,
    pub joints: u64,
}

/// Inspection snapshot for either 2D (`dimension == 2`) or 3D (`dimension == 3`) physics.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicsDimensionInspection {
    pub dimension: u8,
    pub active_bodies: u64,
    pub sleeping_bodies: u64,
    pub total_bodies: u64,
    pub colliders: u64,
    pub joints: u64,
    pub step: PhysicsStepStats,
    pub worlds: Vec<PhysicsWorldSummary>,
}

/// Combined `"acacia.physics"` snapshot carrying whichever dimensions are active in the world.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicsInspection {
    pub dim2: Option<PhysicsDimensionInspection>,
    pub dim3: Option<PhysicsDimensionInspection>,
}

/// Decode a [`PhysicsInspection`] payload emitted on `"acacia.physics"`.
pub fn decode_physics_inspection(payload: &[u8]) -> Result<PhysicsInspection, String> {
    typed_payload::decode(PHYSICS_INSPECTION_PAYLOAD, payload).map_err(|err| err.to_string())
}

#[derive(Default)]
struct AtomicStepStats {
    steps: AtomicU64,
    cleanup_us: AtomicU64,
    sync_us: AtomicU64,
    solve_us: AtomicU64,
    writeback_us: AtomicU64,
    publish_us: AtomicU64,
}

impl AtomicStepStats {
    fn record(&self, phase: PhysicsPhase, elapsed_us: u64) {
        let slot = match phase {
            PhysicsPhase::Cleanup => &self.cleanup_us,
            PhysicsPhase::Sync => &self.sync_us,
            PhysicsPhase::Solve => {
                self.steps.fetch_add(1, Ordering::Relaxed);
                &self.solve_us
            }
            PhysicsPhase::Writeback => &self.writeback_us,
            PhysicsPhase::Publish => &self.publish_us,
        };
        slot.store(elapsed_us, Ordering::Relaxed);
    }

    fn snapshot(&self) -> PhysicsStepStats {
        let cleanup_us = self.cleanup_us.load(Ordering::Relaxed);
        let sync_us = self.sync_us.load(Ordering::Relaxed);
        let solve_us = self.solve_us.load(Ordering::Relaxed);
        let writeback_us = self.writeback_us.load(Ordering::Relaxed);
        let publish_us = self.publish_us.load(Ordering::Relaxed);
        PhysicsStepStats {
            steps: self.steps.load(Ordering::Relaxed),
            cleanup_us,
            sync_us,
            solve_us,
            writeback_us,
            publish_us,
            total_us: cleanup_us
                .saturating_add(sync_us)
                .saturating_add(solve_us)
                .saturating_add(writeback_us)
                .saturating_add(publish_us),
        }
    }
}

/// Dimension-specific reader callback installed by `acacia-physics2d` / `acacia-physics3d`.
pub type PhysicsDimensionReader =
    Arc<dyn Fn(&World, PhysicsStepStats) -> Option<PhysicsDimensionInspection> + Send + Sync>;

/// World resource coordinating 2D and 3D inspection readers and atomic phase timings.
#[derive(Clone, Default)]
pub struct PhysicsInspectionState {
    metrics_2d: Arc<AtomicStepStats>,
    metrics_3d: Arc<AtomicStepStats>,
    reader_2d: Option<PhysicsDimensionReader>,
    reader_3d: Option<PhysicsDimensionReader>,
}

impl Resource for PhysicsInspectionState {}

impl PhysicsInspectionState {
    pub fn register_2d(&mut self, reader: PhysicsDimensionReader) {
        self.reader_2d = Some(reader);
    }

    pub fn register_3d(&mut self, reader: PhysicsDimensionReader) {
        self.reader_3d = Some(reader);
    }

    pub fn record_phase(&self, dim: PhysicsDimension, phase: PhysicsPhase, elapsed_us: u64) {
        let metrics = match dim {
            PhysicsDimension::Dim2 => &self.metrics_2d,
            PhysicsDimension::Dim3 => &self.metrics_3d,
        };
        metrics.record(phase, elapsed_us);
    }

    pub fn snapshot_2d(&self, world: &World) -> Option<PhysicsDimensionInspection> {
        self.reader_2d
            .as_ref()
            .and_then(|reader| reader(world, self.metrics_2d.snapshot()))
    }

    pub fn snapshot_3d(&self, world: &World) -> Option<PhysicsDimensionInspection> {
        self.reader_3d
            .as_ref()
            .and_then(|reader| reader(world, self.metrics_3d.snapshot()))
    }

    pub fn step_stats(&self, dim: PhysicsDimension) -> PhysicsStepStats {
        match dim {
            PhysicsDimension::Dim2 => self.metrics_2d.snapshot(),
            PhysicsDimension::Dim3 => self.metrics_3d.snapshot(),
        }
    }
}

/// RAII scope guard recording the elapsed microseconds for one physics phase.
pub struct PhysicsPhaseGuard<'a> {
    state: Option<&'a PhysicsInspectionState>,
    dim: PhysicsDimension,
    phase: PhysicsPhase,
    started_at: Option<Instant>,
}

impl<'a> PhysicsPhaseGuard<'a> {
    pub fn begin(state: Option<&'a PhysicsInspectionState>, dim: PhysicsDimension, phase: PhysicsPhase) -> Self {
        let started_at = state.is_some().then(Instant::now);
        Self {
            state,
            dim,
            phase,
            started_at,
        }
    }
}

impl Drop for PhysicsPhaseGuard<'_> {
    fn drop(&mut self) {
        let (Some(state), Some(started)) = (self.state, self.started_at) else {
            return;
        };
        let elapsed_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        state.record_phase(self.dim, self.phase, elapsed_us);
    }
}

/// [`InspectionProvider`] serving the unified `"acacia.physics"` domain.
pub struct PhysicsInspectionProvider;

/// Constructs a boxed [`PhysicsInspectionProvider`].
pub fn physics_inspection_provider() -> Box<dyn InspectionProvider> {
    Box::new(PhysicsInspectionProvider)
}

/// Registers [`PhysicsInspectionProvider`] on targets without `linkme` distributed slices.
pub fn ensure_linked_inspection_registered() {
    #[cfg(target_arch = "wasm32")]
    acacia_inspection::register_linked_provider(acacia_inspection::InspectionProviderFactory(
        physics_inspection_provider,
    ));
}

/// Ensures [`PhysicsInspectionState`] exists in `world` and invokes `configure` on it.
pub fn configure_physics_inspection(world: &mut World, configure: impl FnOnce(&mut PhysicsInspectionState)) {
    ensure_linked_inspection_registered();
    if let Some(state) = world.get_resource_mut::<PhysicsInspectionState>() {
        configure(state);
        return;
    }
    let mut state = PhysicsInspectionState::default();
    configure(&mut state);
    world.insert_resource(state);
}

#[cfg(not(target_arch = "wasm32"))]
#[acacia_inspection::linkme::distributed_slice(LINKED_INSPECTION_PROVIDERS)]
#[linkme(crate = acacia_inspection::linkme)]
static LINKED_PHYSICS_INSPECTION: InspectionProviderFactory = InspectionProviderFactory(physics_inspection_provider);

impl InspectionProvider for PhysicsInspectionProvider {
    fn domain(&self) -> &str {
        PHYSICS_INSPECTION_DOMAIN
    }

    fn capture(&self, world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let Some(state) = world.get_resource::<PhysicsInspectionState>() else {
            return Ok(Vec::new());
        };
        let inspection = PhysicsInspection {
            dim2: state.snapshot_2d(world),
            dim3: state.snapshot_3d(world),
        };
        if inspection.dim2.is_none() && inspection.dim3.is_none() {
            return Ok(Vec::new());
        }
        let payload = typed_payload::encode(PHYSICS_INSPECTION_PAYLOAD, &inspection).map_err(|err| err.to_string())?;
        Ok(vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload,
        }])
    }
}

#[cfg(test)]
mod tests {
    use acacia_app::App;
    use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};

    use super::*;

    #[test]
    fn linked_physics_provider_combines_2d_and_3d_readers_and_step_timings() {
        let registry = InspectionRegistry::from_linked();
        assert!(registry.domains().contains(&PHYSICS_INSPECTION_DOMAIN));

        let mut app = App::new();
        let mut state = PhysicsInspectionState::default();
        state.register_2d(Arc::new(|_world, step| {
            Some(PhysicsDimensionInspection {
                dimension: 2,
                active_bodies: 3,
                sleeping_bodies: 1,
                total_bodies: 4,
                colliders: 5,
                joints: 1,
                step,
                worlds: Vec::new(),
            })
        }));
        state.register_3d(Arc::new(|_world, step| {
            Some(PhysicsDimensionInspection {
                dimension: 3,
                active_bodies: 7,
                sleeping_bodies: 2,
                total_bodies: 9,
                colliders: 10,
                joints: 3,
                step,
                worlds: Vec::new(),
            })
        }));
        state.record_phase(PhysicsDimension::Dim2, PhysicsPhase::Solve, 120);
        state.record_phase(PhysicsDimension::Dim3, PhysicsPhase::Cleanup, 40);
        state.record_phase(PhysicsDimension::Dim3, PhysicsPhase::Solve, 250);
        app.add_resource(state);

        let session = PlaySessionId::fresh();
        let reply = registry
            .answer_capture(
                Some(session),
                2,
                InspectionRequest {
                    session,
                    domain: PHYSICS_INSPECTION_DOMAIN.to_owned(),
                    query: Vec::new(),
                },
                &app.world,
            )
            .expect("physics capture succeeds");
        let snapshot = decode_physics_inspection(&reply.records[0].payload).unwrap();
        let dim2 = snapshot.dim2.expect("2d present");
        let dim3 = snapshot.dim3.expect("3d present");
        assert_eq!(dim2.active_bodies, 3);
        assert_eq!(dim2.sleeping_bodies, 1);
        assert_eq!(dim2.step.steps, 1);
        assert_eq!(dim2.step.solve_us, 120);
        assert_eq!(dim3.total_bodies, 9);
        assert_eq!(dim3.joints, 3);
        assert_eq!(dim3.step.cleanup_us, 40);
        assert_eq!(dim3.step.solve_us, 250);
        assert_eq!(dim3.step.total_us, 290);
    }
}
