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

pub use attach::{UiExtensionAttachments, UiExtensionElement};
pub use driver::ui_extension_system;

use acacia_ecs::{Resource, World};
use acacia_ui_paint::{UiDynamicImageSources, UiDynamicSourceFormat, UiDynamicSourceId};

use crate::mounted::{UiDocumentStore, UiHandleRefusal};

/// Why a package's request on one of its elements was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiExtensionRefusal {
    /// The handle names nothing on the instance it was given to: it belongs to
    /// an earlier mount, or to another canvas.
    Handle(UiHandleRefusal),
    /// The value name is outside the package's own authoring fragment. A
    /// package writes what it published and nothing else, so `class`, `style`
    /// and the core control attributes stay out of its reach.
    NotOwned { name: String },
    /// The element already has a dynamic image source. One element presents one
    /// source; attaching a second would silently retire frames the first still
    /// produces.
    AlreadyAttached,
}

impl From<UiHandleRefusal> for UiExtensionRefusal {
    fn from(refusal: UiHandleRefusal) -> Self {
        Self::Handle(refusal)
    }
}

impl std::fmt::Display for UiExtensionRefusal {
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
pub trait UiMountedExtension: Send + Sync + 'static {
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
    fn on_mount(&self, frame: &mut UiExtensionFrame<'_>, element: UiExtensionElement) {
        let _ = (frame, element);
    }

    /// Advance every live element of this extension by one frame.
    fn update(&self, frame: &mut UiExtensionFrame<'_>) {
        let _ = frame;
    }

    /// One of this extension's elements is gone. Its handle no longer resolves,
    /// so reads and writes through it are refused; the identity itself is still
    /// the key the extension filed its own state under.
    fn on_unmount(&self, frame: &mut UiExtensionFrame<'_>, element: UiExtensionElement) {
        let _ = (frame, element);
    }
}

/// The mounted extensions this runtime has.
///
/// A package's plugin registers its extension here beside the package
/// descriptor it registers in [`crate::packages::UiPackageRegistry`]: the
/// descriptor is what lets a document mount, this is what makes its elements
/// do anything.
#[derive(Default)]
pub struct UiMountedExtensions {
    extensions: Vec<Box<dyn UiMountedExtension>>,
}

impl Resource for UiMountedExtensions {}

impl std::fmt::Debug for UiMountedExtensions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiMountedExtensions")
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

impl UiMountedExtensions {
    /// A runtime with no mounted extensions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `extension`, replacing whatever a previous registration of the
    /// same key left. Reinstalling a plugin therefore keeps one extension per
    /// key rather than running its callbacks twice.
    pub fn register(&mut self, extension: Box<dyn UiMountedExtension>) {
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
    pub fn iter(&self) -> impl Iterator<Item = &dyn UiMountedExtension> {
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
/// ([`UiDocumentStore`], [`UiMountedExtensions`] and
/// [`acacia_ui_paint::UiDynamicImageSources`]); they are put back when the
/// frame ends. A package reaches its own resources through it as usual.
pub struct UiExtensionFrame<'a> {
    /// Everything except the mounted UI state.
    pub world: &'a mut World,
    /// This extension's elements, and everything it may do with them.
    pub elements: UiExtensionElements<'a>,
}

impl UiExtensionFrame<'_> {
    /// Show `image` in one of this extension's elements through
    /// [`crate::element_image::UiElementImages`], or with `None` stop showing it.
    pub fn set_element_image(
        &mut self,
        element: UiExtensionElement,
        image: Option<crate::element_image::UiElementImage>,
    ) -> Result<(), crate::element_image::UiElementImageRefusal> {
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
pub struct UiExtensionElements<'a> {
    pub store: &'a mut UiDocumentStore,
    pub sources: &'a mut UiDynamicImageSources,
    pub rows: &'a [UiExtensionElement],
    pub(crate) owned_values: &'static [&'static str],
}

impl UiExtensionElements<'_> {
    /// This extension's live elements, in mount order.
    ///
    /// During `on_unmount` the departing element is not in here: it is the
    /// callback's own argument.
    pub fn iter(&self) -> impl Iterator<Item = UiExtensionElement> + '_ {
        self.rows.iter().copied()
    }

    /// One of this extension's live elements by position, so an extension can
    /// walk them by index while it writes through the same borrow.
    pub fn get(&self, index: usize) -> Option<UiExtensionElement> {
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
    pub fn value(&self, element: UiExtensionElement, name: &str) -> Result<Option<&str>, UiExtensionRefusal> {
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
        element: UiExtensionElement,
        name: &str,
        value: &str,
    ) -> Result<bool, UiExtensionRefusal> {
        if !self.owned_values.contains(&name) {
            return Err(UiExtensionRefusal::NotOwned { name: name.to_owned() });
        }
        Ok(self.instance_mut(element)?.set_value(element.element, name, value)?)
    }

    /// The text one of this extension's elements displays.
    pub fn read_text(&self, element: UiExtensionElement) -> Result<Option<String>, UiExtensionRefusal> {
        Ok(self.instance(element)?.read_text(element.element)?)
    }

    /// Replace the text of one of this extension's elements, reporting whether
    /// it changed. An element with element children or several text runs holds
    /// no single writable slot and is refused.
    pub fn set_text(&mut self, element: UiExtensionElement, value: &str) -> Result<bool, UiExtensionRefusal> {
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
        element: UiExtensionElement,
        format: UiDynamicSourceFormat,
    ) -> Result<UiDynamicSourceId, UiExtensionRefusal> {
        let instance = self
            .store
            .get_mut(element.canvas)
            .ok_or(UiHandleRefusal::ForeignInstance)?;
        let node = instance.resolve(element.element)?;
        if instance.dynamic_image_at(node).is_some() {
            return Err(UiExtensionRefusal::AlreadyAttached);
        }
        let id = UiDynamicSourceId::new(instance.target_window, element.element);
        let mut live = instance.live_node_mut(node).ok_or(UiHandleRefusal::Stale)?;
        live.set_dynamic_image(Some(id));
        self.sources.register(id, format);
        Ok(id)
    }

    /// The dynamic image source attached to this element, when it has one.
    pub fn dynamic_image(&self, element: UiExtensionElement) -> Result<Option<UiDynamicSourceId>, UiExtensionRefusal> {
        let instance = self.instance(element)?;
        let node = instance.resolve(element.element)?;
        Ok(instance.dynamic_image_at(node))
    }

    /// Take this element's dynamic image source away, reporting whether it had
    /// one. The element goes back to drawing whatever its style says.
    pub fn detach_dynamic_image(&mut self, element: UiExtensionElement) -> Result<bool, UiExtensionRefusal> {
        let instance = self
            .store
            .get_mut(element.canvas)
            .ok_or(UiHandleRefusal::ForeignInstance)?;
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

    fn instance(&self, element: UiExtensionElement) -> Result<&crate::mounted::MountedUiInstance, UiExtensionRefusal> {
        self.store
            .get(element.canvas)
            .ok_or(UiExtensionRefusal::Handle(UiHandleRefusal::ForeignInstance))
    }

    fn instance_mut(
        &mut self,
        element: UiExtensionElement,
    ) -> Result<&mut crate::mounted::MountedUiInstance, UiExtensionRefusal> {
        self.store
            .get_mut(element.canvas)
            .ok_or(UiExtensionRefusal::Handle(UiHandleRefusal::ForeignInstance))
    }
}

#[cfg(test)]
#[path = "tests/extension/mod.rs"]
mod tests;
