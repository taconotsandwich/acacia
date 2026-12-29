//! Per-object material overrides on the scenes that draw one shared material.

use acacia_app::App;
use acacia_ecs::{Active, Entity};
use acacia_render::material::MaterialPropertyKind;
use acacia_render3d::engine::{
    MaterialBindingLayouts, apply_set, check_set_uniform, property_check, world_renderer_material,
};
use acacia_render3d::{BillboardRenderer, MaterialOverrides, MeshRenderer, unlit_material_keys};

/// Give one renderer in `every` its own base color, which each built-in kind
/// has under the same key, so each overridden renderer writes its own uniform
/// entry into the shared override table.
pub(crate) fn override_base_color(app: &mut App, every: usize) {
    let mut renderers: Vec<Entity> = Vec::new();
    app.world
        .query_each::<(Entity, &MeshRenderer), Active, ()>(|(entity, _)| renderers.push(entity));
    app.world
        .query_each::<(Entity, &BillboardRenderer), Active, ()>(|(entity, _)| renderers.push(entity));
    let (key, kind) = (unlit_material_keys::BASE_COLOR, MaterialPropertyKind::Color);
    for (index, &entity) in renderers.iter().step_by(every).enumerate() {
        let material = world_renderer_material(&app.world, entity).expect("one renderer");
        let property = property_check(&app.world.resource::<MaterialBindingLayouts>(), material, key, kind)
            .expect("every built-in kind has a base color");
        let color = [(index % 256) as f32 / 255.0, 0.5, 0.25, 0.5].map(f32::to_bits);
        let overrides = &mut *app
            .world
            .get_component_mut::<MaterialOverrides>(entity)
            .expect("a renderer carries its overrides");
        let write = check_set_uniform(overrides, property, key, kind, color).expect("a finite color");
        apply_set(overrides, write);
    }
}
