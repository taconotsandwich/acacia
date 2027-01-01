use acacia::{
    app::{AppExit, Time},
    core::{AssetId, RangeInt},
    ecs::CollisionFilter,
    mathematics::Vec3,
    node::NodeAsset,
    plugin::PluginHost,
};

fn main() {
    let _ = std::any::TypeId::of::<AppExit>();
    let _ = std::any::TypeId::of::<Time>();
    let _ = std::any::TypeId::of::<AssetId>();
    let _ = std::any::TypeId::of::<CollisionFilter>();
    let _ = std::any::TypeId::of::<Vec3>();
    let _ = std::any::TypeId::of::<NodeAsset>();
    let _ = std::any::TypeId::of::<PluginHost>();
    let _ = std::any::TypeId::of::<RangeInt>();
    println!("acacia-rust-facade-core-ok");
}
