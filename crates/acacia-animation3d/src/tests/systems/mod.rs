use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

include!("fixtures.rs");
include!("frame_demand.rs");
include!("entity_evaluation.rs");
include!("entity_evaluation_scratch.rs");
include!("root_motion.rs");
include!("render_targets.rs");
include!("transform_animation_targets.rs");
include!("bind_correction.rs");
include!("skinning_and_sockets.rs");
include!("blend_spaces.rs");
include!("runtime_assets.rs");
include!("graph_loading.rs");
include!("graph_rebinding.rs");
include!("montage_playback.rs");

mod state_playback;
