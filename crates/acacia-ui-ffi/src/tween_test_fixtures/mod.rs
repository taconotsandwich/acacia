mod images;
mod scene;

use acacia_core::Entity;
use acacia_scripting_core::ffi::access::write_world;
use acacia_ui_api::UiElementId;
use acacia_ui_mount::{UICanvas, UiDocumentStore};

fn entity(bits: u64) -> Entity {
    Entity::new(bits as u32, (bits >> 32) as u32)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_scripting_core::abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_ui_install() -> u64 {
    std::panic::catch_unwind(|| {
        write_world(|world| {
            let (canvas, _, _) = scene::install(world);
            (u64::from(canvas.generation()) << 32) | u64::from(canvas.index())
        })
        .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_scripting_core::abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_ui_element(canvas: u64, second: u8, generation: u8) -> u64 {
    std::panic::catch_unwind(|| {
        write_world(|world| {
            let store = world.get_resource::<UiDocumentStore>()?;
            let state = store.get(entity(canvas))?;
            let element = state.element_handle(match second {
                0 => "first",
                1 => "second",
                _ => "image",
            })?;
            Some(if generation == 0 {
                element.slot
            } else {
                element.generation.into()
            })
        })
        .flatten()
        .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_scripting_core::abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_ui_value(canvas: u64, slot: u64, generation: u32, field: u8) -> f32 {
    std::panic::catch_unwind(|| {
        write_world(|world| {
            let store = world.get_resource::<UiDocumentStore>()?;
            let state = store.get(entity(canvas))?;
            let index = state.resolve(UiElementId::new(slot, generation)).ok()?;
            let style = state.style(index);
            Some(match field {
                0 => match style.width {
                    acacia_ui_style::LengthPercentageAuto::Px(v) => v,
                    _ => f32::NAN,
                },
                1 => style.opacity,
                2 => match style.translate.x {
                    acacia_ui_style::LengthPercentage::Px(v) => v,
                    _ => f32::NAN,
                },
                3 => match style.translate.y {
                    acacia_ui_style::LengthPercentage::Px(v) => v,
                    _ => f32::NAN,
                },
                4 => style.background_color.r,
                5 => style.background_color.g,
                6 => style.background_color.b,
                7 => style.background_color.a,
                8 => style.scale.x,
                9 => style.scale.y,
                10 => style.rotate.radians(),
                11 => f32::from(
                    state
                        .capture_style(
                            UiElementId::new(slot, generation),
                            acacia_ui_style::longhand_id("width")?,
                        )
                        .ok()?
                        .presentation()
                        .is_some(),
                ),
                12 => state.layout_rect(index)?.width,
                13 => match style.max_width {
                    acacia_ui_style::LengthPercentageAuto::Px(v) => v,
                    _ => f32::NAN,
                },
                14..=17 => {
                    let position = if field < 16 {
                        style.background_position.first().copied().unwrap_or_default()
                    } else {
                        style.object_position
                    };
                    let axis = if field.is_multiple_of(2) {
                        position.x
                    } else {
                        position.y
                    };
                    match axis {
                        acacia_ui_style::BackgroundPositionAxis::Offset(acacia_ui_style::LengthPercentage::Px(v)) => v,
                        _ => f32::NAN,
                    }
                }
                18 => match style.material_properties.get("mix") {
                    Some(acacia_value::Value::Float(v)) => *v as f32,
                    _ => f32::NAN,
                },
                19 | 20 => match style.material_properties.get("uv_scale") {
                    Some(acacia_value::Value::Vec2(v)) => {
                        if field == 19 {
                            v.x
                        } else {
                            v.y
                        }
                    }
                    _ => f32::NAN,
                },
                21..=23 => match style.material_properties.get("offset") {
                    Some(acacia_value::Value::Vec3(v)) => v.to_array()[(field - 21) as usize],
                    _ => f32::NAN,
                },
                24..=27 => match style.material_properties.get("bounds") {
                    Some(acacia_value::Value::Vec4(v)) => v.to_array()[(field - 24) as usize],
                    _ => f32::NAN,
                },
                28..=31 => match style.material_properties.get("tint") {
                    Some(acacia_value::Value::Color(c)) => [c.r, c.g, c.b, c.a][(field - 28) as usize],
                    _ => f32::NAN,
                },
                32 => style.fill.resolve(style.color).r,
                33 => style.fill.resolve(style.color).g,
                34 => style.fill.resolve(style.color).b,
                35 => style.fill.resolve(style.color).a,
                36 => style.text_stroke_width,
                _ => return None,
            })
        })
        .flatten()
        .unwrap_or(f32::NAN)
    })
    .unwrap_or(f32::NAN)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_scripting_core::abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_ui_change(canvas: u64, change: u8) -> u8 {
    std::panic::catch_unwind(|| {
        write_world(|world| {
            let canvas = entity(canvas);
            match change {
                0 => {
                    world.despawn(canvas);
                }
                1 => {
                    world.remove_component::<UICanvas>(canvas);
                }
                2 => {
                    let document = scene::document(true);
                    if let Some(state) = world
                        .get_resource_mut::<UiDocumentStore>()
                        .and_then(|s| s.get_mut(canvas))
                    {
                        acacia_ui_mount::systems::canvas_sync::replace_canvas_state_document(state, &document);
                    }
                }
                3 => {
                    if let Some(store) = world.get_resource_mut::<UiDocumentStore>() {
                        store.remove(canvas);
                    }
                }
                4 => scene::settle(world),
                5 => images::image_metrics(world, [80., 20.]),
                6 => images::image_metrics(world, [120., 120.]),
                _ => return 0,
            }
            1
        })
        .unwrap_or(0)
    })
    .unwrap_or(0)
}
