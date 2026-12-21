use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_paint::UIImageSource;
use acacia_ui_style::{Display, Visibility};

use super::{UIExtensionElement, UIExtensionElements, UIExtensionRefusal};
use crate::components::UILayoutState;
use crate::ecs_dom::UIWorldViews;

impl UIExtensionElements<'_> {
    pub fn set_image_placement(
        &mut self,
        world: &mut World,
        element: UIExtensionElement,
        placement: Option<acacia_ui_paint::UIImagePlacement>,
    ) -> Result<bool, UIExtensionRefusal> {
        let instance = self.instance_mut(element)?;
        let node = instance.resolve(world, element.element)?;
        let changed = {
            let Some(layout) = world.get_component_mut::<UILayoutState>(node) else {
                return Err(crate::UIHandleRefusal::Stale.into());
            };
            if layout.image_placement == placement {
                false
            } else {
                layout.image_placement = placement;
                true
            }
        };
        if changed {
            instance.mark_dirty_slot(world, node, acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
        }
        Ok(changed)
    }

    pub fn authored_id(
        &self,
        world: &World,
        element: UIExtensionElement,
    ) -> Result<Option<String>, UIExtensionRefusal> {
        let instance = self.instance(element)?;
        let node = instance.resolve(world, element.element)?;
        let views = UIWorldViews::new(world);
        let tree = views.tree(instance);
        let id = tree.authored_id(node);
        Ok(id
            .filter(|id| {
                tree.pre_order()
                    .filter(|&live| tree.authored_id(live) == Some(*id))
                    .take(2)
                    .count()
                    == 1
            })
            .map(str::to_owned))
    }

    pub fn set_catalog_image(
        &mut self,
        world: &mut World,
        element: UIExtensionElement,
        key: Option<&str>,
    ) -> Result<bool, UIExtensionRefusal> {
        let old = self.dynamic_image(world, element)?;
        let instance = self.instance_mut(element)?;
        let node = instance.resolve(world, element.element)?;
        let mut changed = instance.set_image_source_slot(
            world,
            node,
            key.filter(|key| !key.is_empty())
                .map(|key| UIImageSource::Asset(key.to_owned())),
        );
        let cleared_placement = world
            .get_component_mut::<UILayoutState>(node)
            .is_some_and(|l| l.image_placement.take().is_some());
        if cleared_placement {
            instance.mark_dirty_slot(world, node, acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
            changed = true;
        }
        if let Some(id) = old {
            self.sources.unregister(id);
        }
        Ok(changed)
    }

    pub fn picture_is_visible(
        &self,
        world: &World,
        element: UIExtensionElement,
        windows: Option<&acacia_window::Windows>,
    ) -> Result<bool, UIExtensionRefusal> {
        let instance = self.instance(element)?;
        Ok(instance.picture_is_visible(world, element.element, windows)?)
    }
}

impl crate::mounted::MountedUIInstance {
    pub fn image_style(
        &self,
        world: &World,
        element: acacia_ui_api::UIElementId,
    ) -> Result<acacia_ui_paint::UIObjectImageLayout, crate::mounted::UIHandleRefusal> {
        let node = self.resolve(world, element)?;
        Ok(crate::systems::geometry::image_values::ui_object_image_layout(
            &self.style(world, node),
        ))
    }

    pub fn picture_is_visible(
        &self,
        world: &World,
        element: acacia_ui_api::UIElementId,
        windows: Option<&acacia_window::Windows>,
    ) -> Result<bool, crate::mounted::UIHandleRefusal> {
        let node = self.resolve(world, element)?;
        if windows.is_some_and(|windows| windows.get(self.target_window).is_some_and(|window| window.minimized)) {
            return Ok(false);
        }
        Ok(element_is_drawn(world, self, node))
    }
}

fn element_is_drawn(world: &World, instance: &crate::mounted::MountedUIInstance, node: Entity) -> bool {
    let views = UIWorldViews::new(world);
    let view = views.tree(instance);
    if view.style(node).visibility != Visibility::Visible || view.style(node).opacity <= 0.0 {
        return false;
    }
    let laid_out = instance
        .layout_rect(world, instance.root())
        .is_some_and(|root| root.width > 0.0 && root.height > 0.0);
    let coordinates = |node| {
        crate::systems::coordinates::absolute_node_coordinates(
            view,
            &instance.layout_tree,
            &instance.inline_layout,
            node,
        )
    };
    let mut visible = coordinates(node)
        .filter(|_| laid_out)
        .map(|value| value.canvas_border_box());
    let mut current = Some(node);
    while let Some(index) = current {
        if view.style(index).display == Display::None {
            return false;
        }
        if let (Some(rect), Some(at)) = (visible.as_mut(), coordinates(index).filter(|_| laid_out)) {
            let border = at.border_box;
            let bounds = [border.x, border.y, border.width, border.height];
            let clip = if index == instance.root() {
                Some(at.transform.map_rect(bounds))
            } else {
                view.style(index)
                    .overflow()
                    .clip_box(bounds)
                    .map(|clip| at.transform.map_rect(clip))
            };
            if let Some([x, y, width, height]) = clip {
                let right = (rect[0] + rect[2]).min(x + width);
                let bottom = (rect[1] + rect[3]).min(y + height);
                rect[0] = rect[0].max(x);
                rect[1] = rect[1].max(y);
                rect[2] = right - rect[0];
                rect[3] = bottom - rect[1];
            }
            if rect[2] <= 0.0 || rect[3] <= 0.0 {
                return false;
            }
        }
        current = view.parent(index);
    }
    true
}
