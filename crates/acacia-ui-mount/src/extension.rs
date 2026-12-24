//! What a package does with the elements it owns, once they are mounted.

mod attach;
mod driver;
mod presentation;

pub use attach::{UIExtensionAttachments, UIExtensionElement};
pub use driver::ui_extension_system;

use acacia_ecs::{Resource, World};
use acacia_ui_paint::{UIDynamicImageSources, UIDynamicSourceFormat, UIDynamicSourceId};

use crate::components::UILayoutState;
use crate::mounted::{UIDocumentStore, UIHandleRefusal};

/// Why a package's request on one of its elements was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UIExtensionRefusal {
    Handle(UIHandleRefusal),
    NotOwned { name: String },
    AlreadyAttached,
}

impl From<UIHandleRefusal> for UIExtensionRefusal {
    fn from(refusal: UIHandleRefusal) -> Self {
        Self::Handle(refusal)
    }
}

impl std::fmt::Display for UIExtensionRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Handle(refusal) => write!(f, "the handle names no live element: {refusal:?}"),
            Self::NotOwned { name } => write!(f, "`{name}` is not one of this package's own authoring entries"),
            Self::AlreadyAttached => {
                write!(f, "this element already presents a dynamic image source")
            }
        }
    }
}

/// One package's behaviour for the elements it owns.
pub trait UIMountedExtension: Send + Sync + 'static {
    fn key(&self) -> &'static str;
    fn elements(&self) -> &'static [&'static str];

    fn values(&self) -> &'static [&'static str] {
        &[]
    }

    fn on_mount(&self, frame: &mut UIExtensionFrame<'_>, element: UIExtensionElement) {
        let _ = (frame, element);
    }

    fn update(&self, frame: &mut UIExtensionFrame<'_>) {
        let _ = frame;
    }

    fn on_unmount(&self, frame: &mut UIExtensionFrame<'_>, element: UIExtensionElement) {
        let _ = (frame, element);
    }
}

/// The mounted extensions this runtime has.
#[derive(Default)]
pub struct UIMountedExtensions {
    extensions: Vec<Box<dyn UIMountedExtension>>,
}

impl Resource for UIMountedExtensions {}

impl std::fmt::Debug for UIMountedExtensions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UIMountedExtensions")
            .field(
                "keys",
                &self
                    .extensions
                    .iter()
                    .map(|extension| extension.key())
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl UIMountedExtensions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, extension: Box<dyn UIMountedExtension>) {
        match self.extensions.iter_mut().find(|known| known.key() == extension.key()) {
            Some(known) => *known = extension,
            None => self.extensions.push(extension),
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        self.extensions.iter().any(|extension| extension.key() == key)
    }

    pub fn len(&self) -> usize {
        self.extensions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.extensions.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &dyn UIMountedExtension> {
        self.extensions.iter().map(std::convert::AsRef::as_ref)
    }
}

/// One frame of one extension.
pub struct UIExtensionFrame<'a> {
    pub world: &'a mut World,
    pub elements: UIExtensionElements<'a>,
}

impl UIExtensionFrame<'_> {
    pub fn set_element_image(
        &mut self,
        element: UIExtensionElement,
        image: Option<crate::element_image::UIElementImage>,
    ) -> Result<(), crate::element_image::UIElementImageRefusal> {
        crate::element_image::set_element_image_with(
            self.world,
            self.elements.store,
            self.elements.sources,
            element.canvas,
            element.element,
            image,
        )
    }
}

/// The mounted elements one extension owns this frame.
pub struct UIExtensionElements<'a> {
    pub store: &'a mut UIDocumentStore,
    pub sources: &'a mut UIDynamicImageSources,
    pub rows: &'a [UIExtensionElement],
    pub(crate) owned_values: &'static [&'static str],
}

impl UIExtensionElements<'_> {
    pub fn iter(&self) -> impl Iterator<Item = UIExtensionElement> + '_ {
        self.rows.iter().copied()
    }

    pub fn get(&self, index: usize) -> Option<UIExtensionElement> {
        self.rows.get(index).copied()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn value(
        &self,
        world: &World,
        element: UIExtensionElement,
        name: &str,
    ) -> Result<Option<String>, UIExtensionRefusal> {
        Ok(self.instance(element)?.value(world, element.element, name)?)
    }

    pub fn set_value(
        &mut self,
        world: &mut World,
        element: UIExtensionElement,
        name: &str,
        value: &str,
    ) -> Result<bool, UIExtensionRefusal> {
        if !self.owned_values.contains(&name) {
            return Err(UIExtensionRefusal::NotOwned { name: name.to_owned() });
        }
        Ok(self
            .instance_mut(element)?
            .set_value(world, element.element, name, value)?)
    }

    pub fn read_text(&self, world: &World, element: UIExtensionElement) -> Result<Option<String>, UIExtensionRefusal> {
        Ok(self.instance(element)?.read_text(world, element.element)?)
    }

    pub fn set_text(
        &mut self,
        world: &mut World,
        element: UIExtensionElement,
        value: &str,
    ) -> Result<bool, UIExtensionRefusal> {
        Ok(self.instance_mut(element)?.write_text(world, element.element, value)?)
    }

    pub fn attach_dynamic_image(
        &mut self,
        world: &mut World,
        element: UIExtensionElement,
        format: UIDynamicSourceFormat,
    ) -> Result<UIDynamicSourceId, UIExtensionRefusal> {
        let instance = self
            .store
            .get_mut(element.canvas)
            .ok_or(UIHandleRefusal::ForeignInstance)?;
        let node = instance.resolve(world, element.element)?;
        if instance.dynamic_image_at(world, node).is_some() {
            return Err(UIExtensionRefusal::AlreadyAttached);
        }
        let id = UIDynamicSourceId::new(instance.target_window, element.element);
        instance.set_dynamic_image_slot(world, node, Some(id));
        self.sources.register(id, format);
        Ok(id)
    }

    pub fn dynamic_image(
        &self,
        world: &World,
        element: UIExtensionElement,
    ) -> Result<Option<UIDynamicSourceId>, UIExtensionRefusal> {
        let instance = self.instance(element)?;
        let node = instance.resolve(world, element.element)?;
        Ok(instance.dynamic_image_at(world, node))
    }

    pub fn detach_dynamic_image(
        &mut self,
        world: &mut World,
        element: UIExtensionElement,
    ) -> Result<bool, UIExtensionRefusal> {
        let instance = self
            .store
            .get_mut(element.canvas)
            .ok_or(UIHandleRefusal::ForeignInstance)?;
        let node = instance.resolve(world, element.element)?;
        let Some(id) = instance.dynamic_image_at(world, node) else {
            return Ok(false);
        };
        instance.set_dynamic_image_slot(world, node, None);
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(node) {
            layout.image_placement = None;
        }
        self.sources.unregister(id);
        Ok(true)
    }

    fn instance(&self, element: UIExtensionElement) -> Result<&crate::mounted::MountedUIInstance, UIExtensionRefusal> {
        self.store
            .get(element.canvas)
            .ok_or(UIExtensionRefusal::Handle(UIHandleRefusal::ForeignInstance))
    }

    fn instance_mut(
        &mut self,
        element: UIExtensionElement,
    ) -> Result<&mut crate::mounted::MountedUIInstance, UIExtensionRefusal> {
        self.store
            .get_mut(element.canvas)
            .ok_or(UIExtensionRefusal::Handle(UIHandleRefusal::ForeignInstance))
    }
}

#[cfg(test)]
#[path = "tests/extension/mod.rs"]
mod tests;
