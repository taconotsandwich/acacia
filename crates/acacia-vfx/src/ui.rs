//! Mounted UI presentation of a VFX camera's render texture target.
//!
//! `<acacia-vfx camera="...">` binds a mounted UI element to the
//! [`RuntimeRenderTextureEntry`](acacia_gpu::RuntimeRenderTextureEntry) target of the named camera via
//! UI's [`UIDynamicImageSources`](acacia_ui_paint::UIDynamicImageSources) and
//! [`UIElementImages`](acacia_ui_mount::UIElementImages) pipeline. CSS
//! `object-fit` and `object-position` apply automatically like any dynamic image.

use acacia_core::engine::EntityBits;
use std::collections::HashMap;

use acacia_app::App;
use acacia_core::Entity;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_ecs::{Name, Resource, World};
use acacia_render::collect_camera_target_textures;
use acacia_ui_mount::{
    UIExtensionElement, UIExtensionFrame, UIImage, UIMountedExtension, UIMountedExtensions, UIPackageDescriptor,
    UIPackageRegistry,
};

use crate::authoring::{VFX_ATTRIBUTES, VFX_RUNTIME_EXTENSION, vfx_authoring_fragment};

#[derive(Default)]
struct VfxUIScratch {
    targets: HashMap<Entity, u64>,
    camera_name: String,
    warned_refusals: HashMap<(Entity, Entity), u64>,
}

impl Resource for VfxUIScratch {}

/// Mounted UI extension driving `<acacia-vfx>` elements.
pub struct VfxUIExtension;

impl UIMountedExtension for VfxUIExtension {
    fn key(&self) -> &'static str {
        VFX_RUNTIME_EXTENSION
    }

    fn elements(&self) -> &'static [&'static str] {
        &["acacia-vfx"]
    }

    fn values(&self) -> &'static [&'static str] {
        VFX_ATTRIBUTES
    }

    fn on_unmount(&self, frame: &mut UIExtensionFrame<'_>, element: UIExtensionElement) {
        let _ = frame.set_element_image(element, UIImage::nil());
        if let Some(mut scratch) = frame.world.get_resource_mut::<VfxUIScratch>() {
            scratch.warned_refusals.remove(&(element.canvas, element.element));
        }
    }

    fn update(&self, frame: &mut UIExtensionFrame<'_>) {
        if frame.elements.is_empty() {
            if let Some(mut scratch) = frame.world.get_resource_mut::<VfxUIScratch>() {
                scratch.targets.clear();
                scratch.warned_refusals.clear();
            }
            return;
        }
        let mut scratch = frame.world.remove_resource::<VfxUIScratch>().unwrap_or_default();
        collect_camera_target_textures(frame.world, &mut scratch.targets);

        for index in 0..frame.elements.len() {
            let Some(element) = frame.elements.get(index) else {
                continue;
            };
            let visible = {
                let windows = frame.world.get_resource::<acacia_window::Windows>();
                frame
                    .elements
                    .picture_is_visible(frame.world, element, windows.as_deref())
                    .unwrap_or(false)
            };
            scratch.camera_name.clear();
            if let Ok(Some(camera)) = frame.elements.value(frame.world, element, "camera") {
                scratch.camera_name.push_str(&camera);
            }
            let target_bits = if visible {
                resolve_camera_target(frame.world, &scratch.targets, &scratch.camera_name)
            } else {
                None
            };
            let key = (element.canvas, element.element);
            let image = target_bits.map_or(UIImage::nil(), |bits| {
                UIImage::from(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(bits)))
            });
            match frame.set_element_image(element, image) {
                Ok(()) => {
                    scratch.warned_refusals.remove(&key);
                }
                Err(error) => {
                    if let Some(bits) = target_bits
                        && scratch.warned_refusals.insert(key, bits) != Some(bits)
                    {
                        tracing::warn!(
                            %error,
                            camera = %scratch.camera_name,
                            target_texture = bits,
                            "VFX UI camera target refused"
                        );
                    }
                    let _ = frame.set_element_image(element, UIImage::nil());
                }
            }
        }

        scratch.camera_name.clear();
        scratch.targets.clear();
        frame.world.insert_resource(scratch);
    }
}

fn entity_bits(entity: Entity) -> u64 {
    ((entity.generation() as u64) << 32) | entity.index() as u64
}

fn resolve_camera_target(world: &World, targets: &HashMap<Entity, u64>, camera: &str) -> Option<u64> {
    let camera = camera.trim();
    if camera.is_empty() {
        return None;
    }
    let named = targets
        .iter()
        .filter(|&(&entity, &bits)| {
            bits != 0
                && world
                    .get_component::<Name>(entity)
                    .is_some_and(|name| name.as_str() == camera)
        })
        .min_by_key(|&(&entity, _)| entity_bits(entity))
        .map(|(_, &bits)| bits);
    if named.is_some() {
        return named;
    }
    let target_bits = camera.parse::<u64>().ok()?;
    targets
        .iter()
        .find(|&(&entity, &bits)| bits != 0 && entity_bits(entity) == target_bits)
        .map(|(_, &bits)| bits)
}

pub(crate) fn register_vfx_ui(app: &mut App) {
    if app.world.get_resource::<UIPackageRegistry>().is_none() {
        app.add_resource(UIPackageRegistry::new());
    }
    app.world
        .get_resource_mut::<UIPackageRegistry>()
        .expect("UIPackageRegistry just inserted when absent")
        .register(UIPackageDescriptor::from_fragment(&vfx_authoring_fragment()));

    if app.world.get_resource::<UIMountedExtensions>().is_none() {
        app.add_resource(UIMountedExtensions::new());
    }
    app.world
        .get_resource_mut::<UIMountedExtensions>()
        .expect("UIMountedExtensions just inserted when absent")
        .register(Box::new(VfxUIExtension));
}

#[cfg(test)]
#[path = "tests/ui/mod.rs"]
mod tests;
