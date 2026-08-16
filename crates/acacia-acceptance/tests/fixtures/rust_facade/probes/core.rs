use acacia::{
    app::App, asset::AssetKey, core::AssetId, ecs::World, loader::AssetServer, mathematics::Vec3,
    node::NodePlugin,
};

fn main() {
    let _ = App::new();
    let _ = std::any::TypeId::of::<AssetKey>();
    let _ = std::any::TypeId::of::<AssetId>();
    let _ = std::any::TypeId::of::<World>();
    let _ = std::any::TypeId::of::<AssetServer>();
    let _ = std::any::TypeId::of::<Vec3>();
    let _ = std::any::TypeId::of::<NodePlugin>();
    println!("acacia-rust-facade-core-ok");
}
