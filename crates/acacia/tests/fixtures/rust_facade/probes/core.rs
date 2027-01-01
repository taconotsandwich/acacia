use acacia::{
    app::{AppExit, Time},
    core::AssetId,
    ecs::CollisionFilter,
    mathematics::Vector3,
    node::NodeAsset,
    plugin::PluginHost,
    mathematics::RangeInt,
};

fn main() {
    let _ = std::any::TypeId::of::<AppExit>();
    let _ = std::any::TypeId::of::<Time>();
    let _ = std::any::TypeId::of::<AssetId>();
    let _ = std::any::TypeId::of::<CollisionFilter>();
    let _ = std::any::TypeId::of::<Vector3>();
    let _ = std::any::TypeId::of::<NodeAsset>();
    let _ = std::any::TypeId::of::<PluginHost>();
    let _ = std::any::TypeId::of::<RangeInt>();
    println!("acacia-rust-facade-core-ok");
}
