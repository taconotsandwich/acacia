//! What the VFX package adds to the UI authoring surface.
//!
//! This is data: the `<acacia-vfx>` element and `camera` attribute an author may
//! write when both UI and particles/VFX are selected, and the runtime extension
//! key a mounted UI document needs before `<acacia-vfx>` elements can present
//! a VFX camera's render texture target.

use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UIAuthoringEntryKind, UIAuthoringFragment};

/// The owner key every VFX UI authoring entry is filed under.
pub const VFX_AUTHORING_OWNER: &str = "acacia-vfx";

/// The version of the VFX UI authoring schema.
pub const VFX_AUTHORING_SCHEMA_VERSION: u32 = 0;

/// The extension a runtime registers to mount `<acacia-vfx>` elements.
pub const VFX_RUNTIME_EXTENSION: &str = "acacia-vfx.ui";

/// The behavior suite that covers the VFX UI surface.
const VFX_SUITE: &str = "ui_particles";

/// The attributes a `<acacia-vfx>` element accepts.
pub(crate) const VFX_ATTRIBUTES: &[&str] = &["camera"];

/// The VFX package's UI authoring surface.
///
/// # Panics
///
/// Panics when a name here is not a valid descriptor key.
pub fn vfx_authoring_fragment() -> UIAuthoringFragment {
    let owner = DescriptorKey::new(VFX_AUTHORING_OWNER).expect("vfx owner key");
    let extension = DescriptorKey::new(VFX_RUNTIME_EXTENSION).expect("vfx extension key");
    let mut fragment = UIAuthoringFragment::new(owner, VFX_AUTHORING_SCHEMA_VERSION)
        .with_runtime_extension(extension)
        .package_entry(UIAuthoringEntryKind::Element, "acacia-vfx", VFX_SUITE)
        .expect("acacia-vfx is a descriptor name");
    for attribute in VFX_ATTRIBUTES {
        fragment = fragment
            .package_entry(UIAuthoringEntryKind::Attribute, *attribute, VFX_SUITE)
            .expect("vfx attribute names are descriptor names");
    }
    fragment
}
