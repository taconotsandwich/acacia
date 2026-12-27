//! [`SkeletonRenderer`] component, per-slot tint override records, and `.node`
//! optional dark-tint field group.

use acacia_app::{SortLayer, SortOrder};
use acacia_binary::{Table, Value};
use acacia_core::{Color, TextureRef};
use acacia_ecs::Component;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeError};

use crate::skeleton::MAX_SLOTS_2D;

/// Maximum number of separator slots allowed on a single [`SkeletonRenderer`].
pub const MAX_SEPARATOR_SLOTS_2D: usize = 64;

/// Validation error when mutating [`SkeletonRenderer`] properties.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SkeletonRendererError {
    #[error("color channels must be finite")]
    NonFiniteColor,
    #[error("color channels must lie in 0.0..=1.0")]
    ColorOutOfRange,
    #[error("slot index {0} exceeds MAX_SLOTS_2D")]
    SlotIndexOutOfRange(u16),
    #[error("separator slot count {0} exceeds MAX_SEPARATOR_SLOTS_2D")]
    TooManySeparatorSlots(usize),
}

fn validate_unit_color(color: Color) -> Result<Color, SkeletonRendererError> {
    let channels = [color.r, color.g, color.b, color.a];
    if channels.into_iter().any(|c| !c.is_finite()) {
        return Err(SkeletonRendererError::NonFiniteColor);
    }
    if channels.into_iter().any(|c| !(0.0..=1.0).contains(&c)) {
        return Err(SkeletonRendererError::ColorOutOfRange);
    }
    Ok(color)
}

/// Per-slot runtime light and optional dark tint multiplier applied on top of a
/// [`crate::skeleton::SkeletonPose2D`] slot's animated colors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlotTintOverride2D {
    pub color: Color,
    pub dark_color: Option<Color>,
}

impl Default for SlotTintOverride2D {
    fn default() -> Self {
        Self {
            color: Color::WHITE,
            dark_color: None,
        }
    }
}

impl SlotTintOverride2D {
    pub fn new(color: Color, dark_color: Option<Color>) -> Result<Self, SkeletonRendererError> {
        validate_unit_color(color)?;
        if let Some(dark) = dark_color {
            validate_unit_color(dark)?;
        }
        Ok(Self { color, dark_color })
    }
}

/// Descriptor field group encoding [`SkeletonRenderer::dark_color`] as
/// `HasDarkColor` (`Bool`) + `DarkColor` (`Color`).
pub(crate) struct OptionalDarkColorGroup2D;

impl DescriptorFieldGroup for OptionalDarkColorGroup2D {
    type Value = Option<Color>;

    #[cfg(feature = "authoring")]
    fn group_fields(field: &str, display: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        vec![
            acacia_api_desc::FieldDescriptor::new(format!("Has{field}"), acacia_api_desc::FieldType::Bool)
                .with_display_name(format!("Has {display}")),
            acacia_api_desc::FieldDescriptor::new(field, acacia_api_desc::FieldType::Color).with_display_name(display),
        ]
    }

    #[cfg(not(feature = "authoring"))]
    fn group_fields(field: &str, _: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        vec![
            acacia_api_desc::FieldDescriptor::new(format!("Has{field}"), acacia_api_desc::FieldType::Bool),
            acacia_api_desc::FieldDescriptor::new(field, acacia_api_desc::FieldType::Color),
        ]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let has_key = format!("Has{field}");
        match value {
            Some(dark) => {
                table.insert(has_key, true.encode_field());
                table.insert(field.to_string(), dark.encode_field());
            }
            None => {
                table.insert(has_key, false.encode_field());
                table.insert(field.to_string(), Color::BLACK.encode_field());
            }
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let has_key = format!("Has{field}");
        let enabled = match table.get(&has_key) {
            Some(val) => bool::decode_field(component, &has_key, val)?,
            None => false,
        };
        let decoded = match table.get(field) {
            Some(val) => Color::decode_field(component, field, val)?,
            None => Color::BLACK,
        };
        validate_unit_color(decoded)
            .map_err(|err| acacia_node::node_component::field_error(component, field, err.to_string()))?;
        Ok(enabled.then_some(decoded))
    }
}

/// Client-side renderer for an [`crate::skeletal_animator::Animator2D`] entity
/// contributing two-color-tinted, deformed, and clipped 2D skeletal draws to
/// `acacia-render2d`'s shared painter pass.
#[derive(Debug, Clone, PartialEq, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.SkeletonRenderer",
    icon = acacia_node::EditorIcons::PHOTO,
    category = Rendering,
    dimension = Requires2D,
    role = Client
)]
#[component(enableable)]
pub struct SkeletonRenderer {
    #[node_component(rename = "Color", default = Color::WHITE)]
    pub(crate) color: Color,
    #[node_component(rename = "DarkColor", display = "Dark Color", group = OptionalDarkColorGroup2D)]
    pub(crate) dark_color: Option<Color>,
    #[node_component(rename = "Fill", default = Color::CLEAR)]
    pub(crate) fill: Color,
    #[node_component(rename = "SortLayer", display = "Sort Layer")]
    pub(crate) sort_layer: SortLayer,
    #[node_component(rename = "SortOrder", display = "Sort Order")]
    pub(crate) sort_order: SortOrder,
    #[node_component(rename = "Visible", default = true)]
    pub(crate) visible: bool,
    #[node_component(rename = "PremultipliedAlpha", display = "Premultiplied Alpha", default = true)]
    pub(crate) premultiplied_alpha: bool,
    #[node_component(skip, default = TextureRef::nil())]
    pub(crate) texture_override: TextureRef,
    #[node_component(skip, default = Vec::new())]
    pub(crate) slot_tint_overrides: Vec<(u16, SlotTintOverride2D)>,
    #[node_component(skip, default = Vec::new())]
    pub(crate) separator_slots: Vec<u16>,
}

impl Default for SkeletonRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl SkeletonRenderer {
    pub(crate) const fn new() -> Self {
        Self {
            color: Color::WHITE,
            dark_color: None,
            fill: Color::CLEAR,
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
            visible: true,
            premultiplied_alpha: true,
            texture_override: TextureRef::nil(),
            slot_tint_overrides: Vec::new(),
            separator_slots: Vec::new(),
        }
    }

    pub const fn color(&self) -> Color {
        self.color
    }

    pub fn set_color(&mut self, color: Color) -> Result<(), SkeletonRendererError> {
        self.color = validate_unit_color(color)?;
        Ok(())
    }

    pub fn with_color(mut self, color: Color) -> Result<Self, SkeletonRendererError> {
        self.set_color(color)?;
        Ok(self)
    }

    pub const fn dark_color(&self) -> Option<Color> {
        self.dark_color
    }

    pub fn set_dark_color(&mut self, dark_color: Option<Color>) -> Result<(), SkeletonRendererError> {
        if let Some(dark) = dark_color {
            validate_unit_color(dark)?;
        }
        self.dark_color = dark_color;
        Ok(())
    }

    pub fn with_dark_color(mut self, dark_color: Option<Color>) -> Result<Self, SkeletonRendererError> {
        self.set_dark_color(dark_color)?;
        Ok(self)
    }

    pub const fn fill(&self) -> Color {
        self.fill
    }

    pub fn set_fill(&mut self, fill: Color) -> Result<(), SkeletonRendererError> {
        self.fill = validate_unit_color(fill)?;
        Ok(())
    }

    pub fn with_fill(mut self, fill: Color) -> Result<Self, SkeletonRendererError> {
        self.set_fill(fill)?;
        Ok(self)
    }

    pub const fn sort_layer(&self) -> SortLayer {
        self.sort_layer
    }

    pub fn set_sort_layer(&mut self, sort_layer: SortLayer) {
        self.sort_layer = sort_layer;
    }

    #[must_use]
    pub const fn with_sort_layer(mut self, sort_layer: SortLayer) -> Self {
        self.sort_layer = sort_layer;
        self
    }

    pub const fn sort_order(&self) -> SortOrder {
        self.sort_order
    }

    pub fn set_sort_order(&mut self, sort_order: SortOrder) {
        self.sort_order = sort_order;
    }

    #[must_use]
    pub const fn with_sort_order(mut self, sort_order: SortOrder) -> Self {
        self.sort_order = sort_order;
        self
    }

    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    #[must_use]
    pub const fn with_visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Whether texel RGB values are premultiplied by alpha.
    ///
    /// For atlas-backed slots (`texture_override` unset), premultiplied
    /// blending is active when both this flag and the sprite atlas's
    /// premultiplied encoding are `true`. When `texture_override` is set,
    /// imported `Texture` assets do not store premultiplied-alpha metadata, so
    /// this flag alone selects premultiplied (`true`) or straight (`false`)
    /// alpha sampling and blending for the override texture.
    pub const fn premultiplied_alpha(&self) -> bool {
        self.premultiplied_alpha
    }

    /// Sets [`Self::premultiplied_alpha`]. When a [`Self::texture_override`] is
    /// active, set this to `false` for straight-alpha textures (such as
    /// standard unpremultiplied PNGs) and `true` for premultiplied textures.
    pub fn set_premultiplied_alpha(&mut self, premultiplied_alpha: bool) {
        self.premultiplied_alpha = premultiplied_alpha;
    }

    #[must_use]
    pub const fn with_premultiplied_alpha(mut self, premultiplied_alpha: bool) -> Self {
        self.premultiplied_alpha = premultiplied_alpha;
        self
    }

    pub const fn texture_override(&self) -> TextureRef {
        self.texture_override
    }

    /// Overrides the sampled color texture for every drawn slot while keeping
    /// each attachment's normalized UV region within its sprite atlas (so a
    /// recoloured atlas page maps 1:1). Premultiplied versus straight alpha for
    /// the override texture is controlled solely by [`Self::premultiplied_alpha`].
    pub fn set_texture_override(&mut self, texture: TextureRef) {
        self.texture_override = texture;
    }

    #[must_use]
    pub const fn with_texture_override(mut self, texture: TextureRef) -> Self {
        self.texture_override = texture;
        self
    }

    pub fn slot_tint_override(&self, slot: u16) -> Option<SlotTintOverride2D> {
        self.slot_tint_overrides
            .binary_search_by_key(&slot, |(s, _)| *s)
            .ok()
            .map(|idx| self.slot_tint_overrides[idx].1)
    }

    pub fn set_slot_tint_override(
        &mut self,
        slot: u16,
        override_tint: SlotTintOverride2D,
    ) -> Result<(), SkeletonRendererError> {
        if usize::from(slot) >= MAX_SLOTS_2D {
            return Err(SkeletonRendererError::SlotIndexOutOfRange(slot));
        }
        validate_unit_color(override_tint.color)?;
        if let Some(dark) = override_tint.dark_color {
            validate_unit_color(dark)?;
        }
        match self.slot_tint_overrides.binary_search_by_key(&slot, |(s, _)| *s) {
            Ok(idx) => self.slot_tint_overrides[idx].1 = override_tint,
            Err(idx) => self.slot_tint_overrides.insert(idx, (slot, override_tint)),
        }
        Ok(())
    }

    pub fn clear_slot_tint_override(&mut self, slot: u16) -> bool {
        if let Ok(idx) = self.slot_tint_overrides.binary_search_by_key(&slot, |(s, _)| *s) {
            self.slot_tint_overrides.remove(idx);
            true
        } else {
            false
        }
    }

    pub fn clear_slot_tint_overrides(&mut self) {
        self.slot_tint_overrides.clear();
    }

    pub fn separator_slots(&self) -> &[u16] {
        &self.separator_slots
    }

    /// Sets the slot indices at which the skeleton's draw stream splits into
    /// separate painter parts. Part `k` renders at `sort_order + 2 * k`, leaving
    /// odd intermediate orders (`sort_order + 2 * k + 1`) free for external
    /// `SpriteRenderer`s to interleave cleanly between skeleton parts.
    pub fn set_separator_slots(&mut self, mut slots: Vec<u16>) -> Result<(), SkeletonRendererError> {
        if let Some(&bad) = slots.iter().find(|&&s| usize::from(s) >= MAX_SLOTS_2D) {
            return Err(SkeletonRendererError::SlotIndexOutOfRange(bad));
        }
        slots.sort_unstable();
        slots.dedup();
        if slots.len() > MAX_SEPARATOR_SLOTS_2D {
            return Err(SkeletonRendererError::TooManySeparatorSlots(slots.len()));
        }
        self.separator_slots = slots;
        Ok(())
    }

    pub(crate) fn validate_authored(&self) -> Result<(), SkeletonRendererError> {
        validate_unit_color(self.color)?;
        if let Some(dark) = self.dark_color {
            validate_unit_color(dark)?;
        }
        validate_unit_color(self.fill)?;
        Ok(())
    }
}

pub(crate) fn decode_validated_skeleton_renderer(value: &Value) -> Result<SkeletonRenderer, NodeError> {
    use acacia_node::NodeComponent;
    let renderer = SkeletonRenderer::decode_component(value)?;
    renderer
        .validate_authored()
        .map_err(|err| acacia_node::node_component::field_error("SkeletonRenderer", "Color", err.to_string()))?;
    Ok(renderer)
}
