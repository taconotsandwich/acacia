use acacia::{
    animation2d::Animator2D,
    animation3d::Animator3D,
    app::App,
    asset::AssetKey,
    audio::AudioPlugin,
    behavior::BehaviorVm,
    cloth::ClothData,
    core::AssetId,
    ecs::World,
    environment::Atmosphere,
    gpu::{ComputeShaderMetadata, ComputeShaderRegistry},
    graph::GraphViewUI,
    http_server::HttpPlugin,
    image::Texture,
    input::InputResource,
    lighting2d::PointLight2D,
    lighting3d::PointLight3D,
    line::LinePlugin,
    loader::AssetServer,
    material::PbrPlugin,
    mathematics::{Aabb3D, Vec3},
    mesh::Mesh,
    navigation::settings::NavigationSettings,
    navigation2d::NavMeshAgent2D,
    navigation3d::{NavMesh3D, NavMeshAgent3D},
    networking::NetPlugin,
    node::NodePlugin,
    particles::VfxPlugin,
    persistence::{Options, PersistenceRegistry, SaveSystem},
    physics2d::Rigidbody2D,
    physics3d::Rigidbody3D,
    post::BloomConfig,
    rendering::RenderGraph,
    rendering2d::Camera2D,
    rendering3d::Camera3D,
    shader::Shader,
    terrain2d::Terrain2D,
    terrain3d::TerrainData,
    tilemap2d::Tilemap2D,
    tweening::TweenPlugin,
    ui::UIPlugin,
    video::VideoPlugin,
    water::{Buoyancy, WaterSurface},
    window::WindowId,
};

fn existing_public_symbol<T: 'static>() {
    let _ = std::any::TypeId::of::<T>();
}

fn main() {
    existing_public_symbol::<Animator2D>();
    existing_public_symbol::<Animator3D>();
    existing_public_symbol::<App>();
    existing_public_symbol::<AssetKey>();
    existing_public_symbol::<AudioPlugin>();
    existing_public_symbol::<BehaviorVm>();
    existing_public_symbol::<ClothData>();
    existing_public_symbol::<Aabb3D>();
    existing_public_symbol::<AssetId>();
    existing_public_symbol::<World>();
    existing_public_symbol::<Atmosphere>();
    existing_public_symbol::<Shader>();
    existing_public_symbol::<ComputeShaderRegistry>();
    existing_public_symbol::<GraphViewUI>();
    existing_public_symbol::<HttpPlugin>();
    existing_public_symbol::<Texture>();
    existing_public_symbol::<InputResource>();
    existing_public_symbol::<PointLight2D>();
    existing_public_symbol::<PointLight3D>();
    existing_public_symbol::<LinePlugin>();
    existing_public_symbol::<AssetServer>();
    existing_public_symbol::<PbrPlugin>();
    existing_public_symbol::<Vec3>();
    existing_public_symbol::<Mesh>();
    existing_public_symbol::<NavigationSettings>();
    existing_public_symbol::<NavMeshAgent2D>();
    existing_public_symbol::<NavMesh3D>();
    existing_public_symbol::<NavMeshAgent3D>();
    existing_public_symbol::<NetPlugin>();
    existing_public_symbol::<NodePlugin>();
    existing_public_symbol::<Rigidbody3D>();
    existing_public_symbol::<Rigidbody2D>();
    existing_public_symbol::<BloomConfig>();
    existing_public_symbol::<RenderGraph>();
    existing_public_symbol::<Camera2D>();
    existing_public_symbol::<Camera3D>();
    existing_public_symbol::<ComputeShaderMetadata>();
    existing_public_symbol::<SaveSystem>();
    existing_public_symbol::<Options>();
    existing_public_symbol::<PersistenceRegistry>();
    existing_public_symbol::<Terrain2D>();
    existing_public_symbol::<TerrainData>();
    existing_public_symbol::<Tilemap2D>();
    existing_public_symbol::<TweenPlugin>();
    existing_public_symbol::<UIPlugin>();
    existing_public_symbol::<VfxPlugin>();
    existing_public_symbol::<VideoPlugin>();
    existing_public_symbol::<WaterSurface>();
    existing_public_symbol::<Buoyancy>();
    existing_public_symbol::<WindowId>();
}
