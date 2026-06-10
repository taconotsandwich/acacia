use acacia_api_desc::DescriptorId;
use acacia_app::{App, MinimalPlugins};
use acacia_core::{AssetId, Entity};
use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::GpuPlugin;
use acacia_loader::{AssetLoader, LoadContext};
use acacia_material::UnlitPlugin;
use acacia_mesh::MeshLoader;
use acacia_node::file::{component_storage_key, encode_component_payload};
use acacia_node::{NodeComponentRegistry, NodeFile, NodePlugin};
use acacia_render::components::MeshFilter;
use acacia_render::{RenderGraphPlugin, RenderPipeline};

pub fn build_editor_viewport_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_image::ImagePlugin);
    app.add_plugin(RenderGraphPlugin);
    app.add_plugin(GpuPlugin);
    app.add_plugin(UnlitPlugin);
    app.add_plugin(acacia_sprite::SpritePlugin);
    app.add_plugin(acacia_physics2d::Physics2DPlugin);
    app.add_plugin(acacia_tilemap::TilemapPlugin);
    app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
    app.add_plugin(acacia_sprite::SpriteRenderPlugin);
    route_2d_features_through_editor_composite(&mut app);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app
}

fn route_2d_features_through_editor_composite(app: &mut App) {
    let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() else {
        return;
    };
    assert!(
        pipeline.remove_feature("acacia::tilemap"),
        "editor viewport pipeline must contain tilemap rendering"
    );
    assert!(
        pipeline.remove_feature("acacia::sprite"),
        "editor viewport pipeline must contain sprite rendering"
    );
    assert!(
        pipeline.remove_feature("acacia::tonemap"),
        "editor viewport pipeline must contain tonemap"
    );
    assert!(
        pipeline.remove_feature("acacia::composite"),
        "editor viewport pipeline must contain composite"
    );

    pipeline.add_feature(Box::new(acacia_material::TonemapFeature::new()));
    pipeline.add_feature(Box::new(acacia_material::CompositeFeature));
    pipeline.add_feature(Box::new(acacia_tilemap::TilemapRenderFeature::default()));
    pipeline.add_feature(Box::new(acacia_sprite::SpriteRenderFeature::default()));
}

pub fn canonicalize_node_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
) -> (NodeFile, Vec<String>) {
    let mut warnings = Vec::new();
    let mut out = node_file.clone();
    for node in &mut out.nodes {
        let mut canonical = toml::Table::new();
        for (name, value) in node.components.iter() {
            if name.parse::<DescriptorId>().is_ok() {
                canonical.insert(name.clone(), value.clone());
                continue;
            }
            match registry.get_by_name(name) {
                Some(descriptor) => {
                    match encode_component_payload(&descriptor.component_descriptor, value.clone())
                    {
                        Ok(payload) => {
                            canonical
                                .insert(component_storage_key(descriptor.descriptor.id), payload);
                        }
                        Err(err) => warnings.push(format!(
                            "Skipped component '{name}' on '{}': {err}",
                            node.name
                        )),
                    }
                }
                None => warnings.push(format!(
                    "Skipped component '{name}' on '{}': no runtime descriptor registered.",
                    node.name
                )),
            }
        }
        node.components = canonical;

        if !keep_scripts && !node.scripts.is_empty() {
            warnings.push(format!(
                "Scripts on '{}' are not executed in World View.",
                node.name
            ));
            node.scripts = toml::Table::new();
        }
    }
    (out, warnings)
}

pub fn hydrate_mesh_assets(
    world: &mut World,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    let pending: Vec<(Entity, AssetId)> = world
        .iter_all_instances::<MeshFilter>()
        .iter()
        .filter_map(|(entity, filter)| {
            let id = filter.mesh.id();
            if id == AssetId::NIL || filter.mesh.get().is_some() {
                None
            } else {
                Some((*entity, id))
            }
        })
        .collect();

    let loader = MeshLoader;
    let mut loaded = 0;
    for (entity, asset_id) in pending {
        let Some(bytes) = resolve(asset_id) else {
            continue;
        };
        let mut ctx = LoadContext::new(asset_id);
        let mesh = match loader.load(&bytes, &mut ctx) {
            Ok(mesh) => mesh,
            Err(_) => continue,
        };
        if let Some(filter) = world.get_component::<MeshFilter>(entity) {
            filter.mesh.set_loading();
            if filter.mesh.set_loaded(mesh) {
                loaded += 1;
            }
        }
    }
    loaded
}
