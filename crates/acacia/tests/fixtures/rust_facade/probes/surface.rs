use acacia::{
    animation::PlaybackHandle, animation2d::SpriteAnimator, animation3d::Animator3D, app::Time, audio::AudioClip,
    behavior::BehaviorGraph, cloth::ClothSkinningCoefficient, collections::SpatialHandle, compute::ComputeBufferType,
    core::AssetId, ecs::Transform3D, environments::Atmosphere, gizmos::RetainedGizmo3D, http::HttpServer,
    input::Input, lighting2d::PointLight2D, lighting3d::DirectionalLight3D, loader::Text, mathematics::Aabb3D,
    navigation::NavAreaCosts, navigation2d::NavMeshAgent2D, navigation3d::BakeObstacle, networking::NetSession,
    node::NodeAsset, particles::ParticleEffect, particles2d::CpuParticleSystem2D, particles3d::CpuParticleSystem3D,
    persistence::SaveSlotInfo, physics::BodyType, physics2d::Rigidbody2D, physics3d::Rigidbody3D,
    plugin::PluginHost, post::AntiAliasingMode, rendering::CameraViewport, rendering2d::Camera2D,
    rendering3d::Camera3D, script::ScriptCtx, terrain2d::Terrain2D, terrain3d::TerrainData,
    tilemap::TilemapStaggerAxis, tilemap2d::Tilemap2D, tilemap3d::Tilemap3D, mathematics::RangeInt, tweening::TweenClip,
    ui::UICanvas, video::VideoClip, water::WaterSurface, window::WindowId, zones::ZoneLayerMask,
};

fn existing_public_symbol<T: ?Sized + 'static>() {
    let _ = std::any::TypeId::of::<T>();
}

fn main() {
    existing_public_symbol::<PlaybackHandle>();
    existing_public_symbol::<SpriteAnimator>();
    existing_public_symbol::<Animator3D>();
    existing_public_symbol::<Time>();
    existing_public_symbol::<AudioClip>();
    existing_public_symbol::<BehaviorGraph>();
    existing_public_symbol::<ClothSkinningCoefficient>();
    existing_public_symbol::<SpatialHandle>();
    existing_public_symbol::<AssetId>();
    existing_public_symbol::<Transform3D>();
    existing_public_symbol::<Atmosphere>();
    existing_public_symbol::<RetainedGizmo3D>();
    existing_public_symbol::<ComputeBufferType>();
    existing_public_symbol::<HttpServer>();
    existing_public_symbol::<Input>();
    existing_public_symbol::<PointLight2D>();
    existing_public_symbol::<DirectionalLight3D>();
    existing_public_symbol::<Text>();
    existing_public_symbol::<Aabb3D>();
    existing_public_symbol::<NavAreaCosts>();
    existing_public_symbol::<NavMeshAgent2D>();
    existing_public_symbol::<BakeObstacle>();
    existing_public_symbol::<NetSession>();
    existing_public_symbol::<NodeAsset>();
    existing_public_symbol::<ParticleEffect>();
    existing_public_symbol::<CpuParticleSystem2D>();
    existing_public_symbol::<CpuParticleSystem3D>();
    existing_public_symbol::<SaveSlotInfo>();
    existing_public_symbol::<BodyType>();
    existing_public_symbol::<Rigidbody2D>();
    existing_public_symbol::<Rigidbody3D>();
    existing_public_symbol::<PluginHost>();
    existing_public_symbol::<AntiAliasingMode>();
    existing_public_symbol::<CameraViewport>();
    existing_public_symbol::<Camera2D>();
    existing_public_symbol::<Camera3D>();
    existing_public_symbol::<ScriptCtx>();
    existing_public_symbol::<Terrain2D>();
    existing_public_symbol::<TerrainData>();
    existing_public_symbol::<TilemapStaggerAxis>();
    existing_public_symbol::<Tilemap2D>();
    existing_public_symbol::<Tilemap3D>();
    existing_public_symbol::<RangeInt>();
    existing_public_symbol::<TweenClip>();
    existing_public_symbol::<UICanvas>();
    existing_public_symbol::<VideoClip>();
    existing_public_symbol::<WaterSurface>();
    existing_public_symbol::<WindowId>();
    existing_public_symbol::<ZoneLayerMask>();
}
