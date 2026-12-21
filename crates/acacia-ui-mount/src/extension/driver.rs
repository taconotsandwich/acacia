//! The one system that runs every mounted extension.
//!
//! It takes the mounted UI state out of the world for the length of the pass so
//! each extension can hold its own resources and its own elements at the same
//! time without either aliasing the other; everything goes back before the
//! system returns. Registered in `LateUpdate` immediately after
//! `ui_canvas_sync_system`, so an extension sees a mount on the frame it
//! happened and the dirty marks its writes leave are consumed by the style,
//! layout and paint passes of that same frame.

use acacia_ecs::{Resource, World};
use acacia_ui_paint::UIDynamicImageSources;

use crate::mounted::UIDocumentStore;

use super::attach::AttachedRow;
use super::{UIExtensionAttachments, UIExtensionElements, UIExtensionFrame, UIMountedExtensions};

/// Reused buffers, so a frame in which nothing mounts or unmounts allocates
/// nothing.
#[derive(Default)]
struct UIExtensionScratch {
    departed: Vec<AttachedRow>,
    arrived: Vec<AttachedRow>,
    rows: Vec<super::UIExtensionElement>,
}

impl Resource for UIExtensionScratch {}

/// LateUpdate: attach newly mounted elements, advance every extension, and
/// retire what unmounted.
pub fn ui_extension_system(world: &mut World) {
    let Some(extensions) = world.remove_resource::<UIMountedExtensions>() else {
        return;
    };
    if extensions.is_empty() {
        world.insert_resource(extensions);
        return;
    }
    let Some(mut store) = world.remove_resource::<UIDocumentStore>() else {
        world.insert_resource(extensions);
        return;
    };
    let mut sources = world.remove_resource::<UIDynamicImageSources>().unwrap_or_default();
    let mut attachments = world.remove_resource::<UIExtensionAttachments>().unwrap_or_default();
    let mut scratch = world.remove_resource::<UIExtensionScratch>().unwrap_or_default();

    attachments.reconcile(world, &store, &extensions, &mut scratch.departed, &mut scratch.arrived);

    for (index, extension) in extensions.iter().enumerate() {
        scratch.rows.clear();
        scratch.rows.extend(attachments.elements_of(index));

        for row in scratch.departed.iter().filter(|row| row.extension == index) {
            let mut frame = UIExtensionFrame {
                world: &mut *world,
                elements: UIExtensionElements {
                    store: &mut store,
                    sources: &mut sources,
                    rows: &scratch.rows,
                    owned_values: extension.values(),
                },
            };
            extension.on_unmount(&mut frame, row.element);
        }
        for row in scratch.arrived.iter().filter(|row| row.extension == index) {
            let mut frame = UIExtensionFrame {
                world: &mut *world,
                elements: UIExtensionElements {
                    store: &mut store,
                    sources: &mut sources,
                    rows: &scratch.rows,
                    owned_values: extension.values(),
                },
            };
            extension.on_mount(&mut frame, row.element);
        }

        let mut frame = UIExtensionFrame {
            world: &mut *world,
            elements: UIExtensionElements {
                store: &mut store,
                sources: &mut sources,
                rows: &scratch.rows,
                owned_values: extension.values(),
            },
        };
        extension.update(&mut frame);
    }

    // An element that is gone takes its dynamic source with it, whether or not
    // its extension remembered to. The mount that issued a handle is the only
    // one that resolves it, so a source whose element no longer resolves
    // anywhere belongs to a mount that has ended.
    sources.retain(|id| {
        store
            .iter()
            .any(|(_, instance)| instance.resolve(world, id.element).is_ok())
    });

    scratch.departed.clear();
    scratch.arrived.clear();
    scratch.rows.clear();
    world.insert_resource(scratch);
    world.insert_resource(attachments);
    world.insert_resource(sources);
    world.insert_resource(store);
    world.insert_resource(extensions);
}
