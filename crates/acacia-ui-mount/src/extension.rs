//! What a package does with the elements it owns, once they are mounted.
//!
//! An engine package adds elements to the authoring surface -- `<video>` is the
//! first -- and a compiled document that writes one records the package it
//! needs. Mounting already refuses a document whose packages this runtime was
//! not assembled with ([`crate::packages`]), so by the time a document is
//! mounted every element in it has an owner. This module is how that owner
//! reaches it.
//!
//! The contract is deliberately narrow. acacia-ui decides *which* elements a
//! package owns and hands it [`UiElementId`] handles for them, once, at mount;
//! the package decides what they *do*. A package never scans the DOM, never
//! sees a node index it can write through, never synthesizes a CSS declaration,
//! and never keeps a handle across a remount: the mount that issued a handle is
//! the only one that resolves it, so a stale handle is refused rather than
//! silently addressing whatever now sits at that index.

mod attach;
mod driver;
mod presentation;

pub use attach::{UIExtensionAttachments, UIExtensionElement};
pub use driver::ui_extension_system;

use acacia_ecs::{Resource, World};
use acacia_ui_paint::{UIDynamicImageSources, UIDynamicSourceFormat, UIDynamicSourceId};

use crate::mounted::{UIDocumentStore, UIHandleRefusal};

/// Why a package's request on one of its elements was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UIExtensionRefusal {
    /// The handle names nothing on the instance it was given to: it belongs to
    /// an earlier mount, or to another canvas.
    Handle(UIHandleRefusal),
    /// The value name is outside the package's own authoring fragment. A
    /// package writes what it published and nothing else, so `class`, `style`
    /// and the core control attributes stay out of its reach.
    NotOwned { name: String },
    /// The element already has a dynamic image source. One element presents one
    /// source; attaching a second would silently retire frames the first still
    /// produces.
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
///
/// The three callbacks are the whole lifecycle. `on_mount` runs once per
/// element, when a canvas mounts a document that writes it; `update` runs once
/// per frame with every live element of this extension; `on_unmount` runs once
/// per element, when its canvas unmounts or replaces its document. An element's
/// handle is issued before `on_mount` and refused after `on_unmount`, so an
/// extension that keys its own state by handle never outlives what it keys.
pub trait UIMountedExtension: Send + Sync + 'static {
    /// The runtime extension key this implements. It must equal the
    /// `runtime_extension` of the package descriptor its plugin registers,
    /// which is the key documents record.
    fn key(&self) -> &'static str;

    /// The element tags this extension claims, lowercased as the compiler
    /// writes them.
    fn elements(&self) -> &'static [&'static str];

    /// The value names this extension may write, from its own authoring
    /// fragment. Everything outside this list is refused.
    fn values(&self) -> &'static [&'static str] {
        &[]
    }

    /// One of this extension's elements has been mounted.
    fn on_mount(&self, frame: &mut UIExtensionFrame<'_>, element: UIExtensionElement) {
        let _ = (frame, element);
    }

    /// Advance every live element of this extension by one frame.
    fn update(&self, frame: &mut UIExtensionFrame<'_>) {
        let _ = frame;
    }

    /// One of this extension's elements is gone. Its handle no longer resolves,
    /// so reads and writes through it are refused; the identity itself is still
    /// the key the extension filed its own state under.
    fn on_unmount(&self, frame: &mut UIExtensionFrame<'_>, element: UIExtensionElement) {
        let _ = (frame, element);
    }
}

/// The mounted extensions this runtime has.
///
/// A package's plugin registers its extension here beside the package
/// descriptor it registers in [`crate::packages::UIPackageRegistry`]: the
/// descriptor is what lets a document mount, this is what makes its elements
/// do anything.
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
    /// A runtime with no mounted extensions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `extension`, replacing whatever a previous registration of the
    /// same key left. Reinstalling a plugin therefore keeps one extension per
    /// key rather than running its callbacks twice.
    pub fn register(&mut self, extension: Box<dyn UIMountedExtension>) {
        match self.extensions.iter_mut().find(|known| known.key() == extension.key()) {
            Some(known) => *known = extension,
            None => self.extensions.push(extension),
        }
    }

    /// Whether an extension is registered under `key`.
    pub fn contains(&self, key: &str) -> bool {
        self.extensions.iter().any(|extension| extension.key() == key)
    }

    pub fn len(&self) -> usize {
        self.extensions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.extensions.is_empty()
    }

    /// Every registered extension, in registration order. The position of an
    /// extension here is the index an attachment row records.
    pub fn iter(&self) -> impl Iterator<Item = &dyn UIMountedExtension> {
        self.extensions.iter().map(std::convert::AsRef::as_ref)
    }
}

/// One frame of one extension.
///
/// The two halves are separate fields so a package can hold both at once: it
/// reads a value off one of its elements, reaches its own resources in the
/// world, and writes back, without the borrow checker forcing it to buffer
/// anything in between.
///
/// `world` is the world minus the three UI resources this frame lends out
/// ([`UIDocumentStore`], [`UIMountedExtensions`] and
/// [`acacia_ui_paint::UIDynamicImageSources`]); they are put back when the
/// frame ends. A package reaches its own resources through it as usual.
pub struct UIExtensionFrame<'a> {
    /// Everything except the mounted UI state.
    pub world: &'a mut World,
    /// This extension's elements, and everything it may do with them.
    pub elements: UIExtensionElements<'a>,
}

impl UIExtensionFrame<'_> {
    /// Show `image` in one of this extension's elements through
    /// [`crate::element_image::UIElementImages`], or with `None` stop showing it.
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
    /// This extension's live elements, in mount order.
    ///
    /// During `on_unmount` the departing element is not in here: it is the
    /// callback's own argument.
    pub fn iter(&self) -> impl Iterator<Item = UIExtensionElement> + '_ {
        self.rows.iter().copied()
    }

    /// One of this extension's live elements by position, so an extension can
    /// walk them by index while it writes through the same borrow.
    pub fn get(&self, index: usize) -> Option<UIExtensionElement> {
        self.rows.get(index).copied()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// One value of one of this extension's elements: what was written at
    /// runtime, or the authored attribute it started from.
    pub fn value(&self, element: UIExtensionElement, name: &str) -> Result<Option<&str>, UIExtensionRefusal> {
        Ok(self.instance(element)?.value(element.element, name)?)
    }

    /// Write one value onto one of this extension's elements, reporting whether
    /// it changed.
    ///
    /// Only a name from the extension's own authoring fragment is accepted, and
    /// the write lands on the mounted instance: the authored document keeps
    /// saying what the author wrote.
    pub fn set_value(
        &mut self,
        element: UIExtensionElement,
        name: &str,
        value: &str,
    ) -> Result<bool, UIExtensionRefusal> {
        if !self.owned_values.contains(&name) {
            return Err(UIExtensionRefusal::NotOwned { name: name.to_owned() });
        }
        Ok(self.instance_mut(element)?.set_value(element.element, name, value)?)
    }

    /// The text one of this extension's elements displays.
    pub fn read_text(&self, element: UIExtensionElement) -> Result<Option<String>, UIExtensionRefusal> {
        Ok(self.instance(element)?.read_text(element.element)?)
    }

    /// Replace the text of one of this extension's elements, reporting whether
    /// it changed. An element with element children or several text runs holds
    /// no single writable slot and is refused.
    pub fn set_text(&mut self, element: UIExtensionElement, value: &str) -> Result<bool, UIExtensionRefusal> {
        Ok(self.instance_mut(element)?.write_text(element.element, value)?)
    }

    /// Give this element a dynamic image source and report its identity.
    ///
    /// From here on the element draws whatever its owner submits, in place of a
    /// catalog `background-image`: no CSS is written, nothing about the box
    /// changes, and the node repaints once. The identity is the window the
    /// canvas presents on plus the element's handle, so a remount produces a
    /// different one and a frame for the retired source can never land on the
    /// element that replaced it.
    pub fn attach_dynamic_image(
        &mut self,
        element: UIExtensionElement,
        format: UIDynamicSourceFormat,
    ) -> Result<UIDynamicSourceId, UIExtensionRefusal> {
        let instance = self
            .store
            .get_mut(element.canvas)
            .ok_or(UIHandleRefusal::ForeignInstance)?;
        let node = instance.resolve(element.element)?;
        if instance.dynamic_image_at(node).is_some() {
            return Err(UIExtensionRefusal::AlreadyAttached);
        }
        let id = UIDynamicSourceId::new(instance.target_window, element.element);
        let mut live = instance.live_node_mut(node).ok_or(UIHandleRefusal::Stale)?;
        live.set_dynamic_image(Some(id));
        self.sources.register(id, format);
        Ok(id)
    }

    /// The dynamic image source attached to this element, when it has one.
    pub fn dynamic_image(&self, element: UIExtensionElement) -> Result<Option<UIDynamicSourceId>, UIExtensionRefusal> {
        let instance = self.instance(element)?;
        let node = instance.resolve(element.element)?;
        Ok(instance.dynamic_image_at(node))
    }

    /// Take this element's dynamic image source away, reporting whether it had
    /// one. The element goes back to drawing whatever its style says.
    pub fn detach_dynamic_image(&mut self, element: UIExtensionElement) -> Result<bool, UIExtensionRefusal> {
        let instance = self
            .store
            .get_mut(element.canvas)
            .ok_or(UIHandleRefusal::ForeignInstance)?;
        let node = instance.resolve(element.element)?;
        let Some(id) = instance.dynamic_image_at(node) else {
            return Ok(false);
        };
        if let Some(mut live) = instance.live_node_mut(node) {
            live.set_dynamic_image(None);
            live.state_mut().image_placement = None;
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
