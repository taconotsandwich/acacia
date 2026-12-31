#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_graph::{DescriptorKey, GraphCompilerRegistry};
use acacia_import_core::ImporterRegistry;

mod acaciadata_graph;
#[cfg(feature = "import-worker-fixtures")]
mod fixture_compilers;

pub use acaciadata_graph::GraphImporter;

/// Runtime package availability for Graph compiler domains.
#[derive(Clone, Copy, Debug, Default)]
pub struct GraphCompilerPackages {
    pub animation2d: bool,
    pub animation3d: bool,
    pub audio: bool,
    pub behavior: bool,
    pub rendering3d: bool,
}

/// Registers the authored Graph typed-data importer and the compilers whose
/// packages are both compiled and enabled for this worker.
pub fn register(registry: &mut impl ImporterRegistry, packages: GraphCompilerPackages) {
    registry.register_typed_data(Arc::new(GraphImporter::new(built_in_graph_compilers(packages))));
}

/// The graph domain keys backed by a compiled and enabled `GraphCompiler` for
/// `packages`, read directly from the importer's compiler registry.
pub fn compiled_domains(packages: GraphCompilerPackages) -> BTreeSet<DescriptorKey> {
    built_in_graph_compilers(packages).domains()
}

fn built_in_graph_compilers(packages: GraphCompilerPackages) -> GraphCompilerRegistry {
    #[cfg(any(
        feature = "animation2d",
        feature = "animation3d",
        feature = "audio",
        feature = "behavior",
        feature = "rendering",
        feature = "import-worker-fixtures"
    ))]
    {
        #[cfg(not(any(
            feature = "animation2d",
            feature = "animation3d",
            feature = "audio",
            feature = "behavior",
            feature = "rendering"
        )))]
        let _ = packages;
        let mut compilers = GraphCompilerRegistry::new();
        #[cfg(feature = "import-worker-fixtures")]
        fixture_compilers::register(&mut compilers);
        #[cfg(feature = "rendering")]
        if packages.rendering3d {
            compilers
                .register(Arc::new(acacia_material::ShaderGraphCompiler::new()))
                .expect("the built-in Shader Graph compiler domain is unique and valid");
        }
        #[cfg(feature = "animation2d")]
        if packages.animation2d {
            compilers
                .register(Arc::new(
                    acacia_animation2d::graph::authoring::AnimationGraph2DCompiler::new(),
                ))
                .expect("the built-in 2D Animation Graph compiler domain is unique and valid");
        }
        #[cfg(feature = "animation3d")]
        if packages.animation3d {
            compilers
                .register(Arc::new(
                    acacia_animation3d::graph::authoring::AnimationGraphCompiler::new(),
                ))
                .expect("the built-in Animation Graph compiler domain is unique and valid");
        }
        #[cfg(feature = "audio")]
        if packages.audio {
            compilers
                .register(Arc::new(acacia_audio_source_graph::authoring::AudioGraphCompiler::new()))
                .expect("the built-in Audio Graph compiler domain is unique and valid");
        }
        #[cfg(feature = "behavior")]
        if packages.behavior {
            compilers
                .register(Arc::new(acacia_behavior::authoring::BehaviorGraphCompiler::new()))
                .expect("the built-in Behavior Graph compiler domain is unique and valid");
        }
        compilers
    }
    #[cfg(not(any(
        feature = "animation2d",
        feature = "animation3d",
        feature = "audio",
        feature = "behavior",
        feature = "rendering",
        feature = "import-worker-fixtures"
    )))]
    {
        let _ = packages;
        GraphCompilerRegistry::new()
    }
}

#[cfg(test)]
#[path = "tests/compiler_registration.rs"]
mod compiler_registration;
