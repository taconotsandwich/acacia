use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_core::AssetId;
use acacia_gpu::{GpuBindGroupId, GpuRenderPipelineId};
use acacia_render3d::MaterialId;
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

use super::{AuthoredMaterialPipelines, MaterialBindGroupStore};
use crate::AuthoredMaterialGpu;
use crate::systems::static_instance_draws::admit_static_material;

#[derive(Clone, Default)]
struct WarnCount(Arc<AtomicUsize>);

impl<S: Subscriber> Layer<S> for WarnCount {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        if *event.metadata().level() == tracing::Level::WARN {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
}

fn authored_gpu(has_opaque: bool, has_transparent: bool) -> AuthoredMaterialGpu {
    let opaque: Arc<[GpuRenderPipelineId]> = if has_opaque {
        Arc::from([GpuRenderPipelineId::PLACEHOLDER])
    } else {
        Arc::from([])
    };
    let transparent: Arc<[GpuRenderPipelineId]> = if has_transparent {
        Arc::from([GpuRenderPipelineId::PLACEHOLDER])
    } else {
        Arc::from([])
    };
    AuthoredMaterialGpu {
        bind_group: GpuBindGroupId::PLACEHOLDER,
        pipelines: AuthoredMaterialPipelines { opaque, transparent },
        surface: None,
    }
}

#[test]
fn authored_static_material_admits_opaque_or_custom_and_warns_once_for_transparent() {
    let mut store = MaterialBindGroupStore::new();
    let warnings = WarnCount::default();
    let subscriber = tracing_subscriber::registry().with(warnings.clone());

    let mixed_id = MaterialId(AssetId::new());
    let mixed = authored_gpu(true, true);
    let custom_only_id = MaterialId(AssetId::new());
    let custom_only = authored_gpu(false, false);
    let transparent_only_id = MaterialId(AssetId::new());
    let transparent_only = authored_gpu(false, true);

    acacia_tracing_test_support::with_subscriber(subscriber, || {
        // Opaque + transparent is admitted (for its opaque/custom passes) and warns once.
        assert!(admit_static_material(mixed_id, None, Some(&mixed), true, &mut store));
        assert!(admit_static_material(mixed_id, None, Some(&mixed), true, &mut store));
        assert_eq!(warnings.0.load(Ordering::SeqCst), 1);

        // Custom-only authored material is admitted without warning.
        assert!(admit_static_material(
            custom_only_id,
            None,
            Some(&custom_only),
            true,
            &mut store
        ));
        assert_eq!(warnings.0.load(Ordering::SeqCst), 1);

        // Transparent-only authored material is rejected and warns once.
        assert!(!admit_static_material(
            transparent_only_id,
            None,
            Some(&transparent_only),
            false,
            &mut store
        ));
        assert!(!admit_static_material(
            transparent_only_id,
            None,
            Some(&transparent_only),
            false,
            &mut store
        ));
        assert_eq!(warnings.0.load(Ordering::SeqCst), 2);
    });
}
