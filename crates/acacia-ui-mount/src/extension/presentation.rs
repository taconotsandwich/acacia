use acacia_ui_paint::UiImageSource;
use acacia_ui_style::{Display, Visibility};

use super::{UiExtensionElement, UiExtensionElements, UiExtensionRefusal};

impl UiExtensionElements<'_> {
    /// Select placement for package-provided content. `None` uses the
    /// element's object-fit and object-position styles.
    pub fn set_image_placement(
        &mut self,
        element: UiExtensionElement,
        placement: Option<acacia_ui_paint::UiImagePlacement>,
    ) -> Result<bool, UiExtensionRefusal> {
        let instance = self.instance_mut(element)?;
        let node = instance.resolve(element.element)?;
        if instance.nodes[node as usize].image_placement == placement {
            return Ok(false);
        }
        instance.nodes[node as usize].image_placement = placement;
        instance.mark_dirty(node, acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
        Ok(true)
    }

    /// The authored identity, resolved through the current mount's handle.
    pub fn authored_id(
        &self,
        element: UiExtensionElement,
    ) -> Result<Option<&str>, UiExtensionRefusal> {
        let instance = self.instance(element)?;
        let node = instance.resolve(element.element)?;
        let authored = &instance.dom().nodes[node as usize];
        let id = authored.local_id.as_deref().or(authored.id.as_deref());
        // Template-local names may occur in several component instances. A
        // package must use the mounted handle for those, never alias them.
        Ok(id.filter(|id| {
            instance
                .dom()
                .nodes
                .iter()
                .filter(|node| node.local_id.as_deref().or(node.id.as_deref()) == Some(*id))
                .take(2)
                .count()
                == 1
        }))
    }

    /// Replace this element's content with a catalog image, or return it to
    /// its authored content. The image follows the ordinary resolver and
    /// paint path; changing it does not write CSS or alter the document.
    pub fn set_catalog_image(
        &mut self,
        element: UiExtensionElement,
        key: Option<&str>,
    ) -> Result<bool, UiExtensionRefusal> {
        let old = self.dynamic_image(element)?;
        let instance = self.instance_mut(element)?;
        let node = instance.resolve(element.element)?;
        let mut changed = instance.set_image_source_at(
            node,
            key.filter(|key| !key.is_empty())
                .map(|key| UiImageSource::Asset(key.to_owned())),
        );
        if instance.nodes[node as usize]
            .image_placement
            .take()
            .is_some()
        {
            instance.mark_dirty(node, acacia_ui_layout::DirtyFlags::PAINT_DIRTY);
            changed = true;
        }
        if let Some(id) = old {
            self.sources.unregister(id);
        }
        Ok(changed)
    }

    /// Whether this element can currently present a picture. Unknown layout
    /// is visible, so a newly mounted source can prepare its first frame.
    pub fn picture_is_visible(
        &self,
        element: UiExtensionElement,
        windows: Option<&acacia_window::Windows>,
    ) -> Result<bool, UiExtensionRefusal> {
        let instance = self.instance(element)?;
        Ok(instance.picture_is_visible(element.element, windows)?)
    }
}

impl crate::mounted::MountedUiInstance {
    /// Computed object-fit and object-position for a live element. Packages
    /// can combine these with their source's display geometry without reading
    /// or changing the authored document.
    pub fn image_style(
        &self,
        element: acacia_ui_api::UiElementId,
    ) -> Result<acacia_ui_paint::UiObjectImageLayout, crate::mounted::UiHandleRefusal> {
        let node = self.resolve(element)?;
        Ok(crate::systems::geometry::image_values::ui_object_image_layout(self.style(node)))
    }

    /// Whether a live element can present pixels, through its current layout,
    /// ancestor clips, and target window. An unknown layout remains visible.
    pub fn picture_is_visible(
        &self,
        element: acacia_ui_api::UiElementId,
        windows: Option<&acacia_window::Windows>,
    ) -> Result<bool, crate::mounted::UiHandleRefusal> {
        let node = self.resolve(element)?;
        if windows.is_some_and(|windows| {
            windows
                .get(self.target_window)
                .is_some_and(|window| window.minimized)
        }) {
            return Ok(false);
        }
        Ok(element_is_drawn(self, node))
    }
}

fn element_is_drawn(instance: &crate::mounted::MountedUiInstance, node: u32) -> bool {
    let view = instance.view();
    if view.style(node).visibility == Visibility::Hidden || view.style(node).opacity <= 0.0 {
        return false;
    }
    let laid_out = instance
        .layout_rect(instance.root())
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
        if view.style(index).display == Display::None || !instance.is_visible_at(index) {
            return false;
        }
        if let (Some(rect), Some(at)) = (visible.as_mut(), coordinates(index).filter(|_| laid_out))
        {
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
