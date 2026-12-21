// An authored `::before` or `::after` rule is what derives a box, and this is
// the pass that reads it: the style system asks the sheet for the slot, the
// layout system measures what the box holds, and the paint system draws it.
// What a box holds is settled by the document -- an `attr()` reads what the
// markup wrote and not what a runtime surface wrote over it.

/// A document whose panel derives a box before its authored child.
pub const DERIVED_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { display: flex; width: 200px; height: 60px; font-size: 16px; }
#panel::before { content: "AB"; color: rgb(255, 0, 0); }
#plain { width: 20px; height: 20px; }
</style></head><body><div id="panel"><div id="plain"></div></div></body></html>"#;

/// What the box at `slot` on `owner` holds, when the style pass derived one.
pub fn derived_content(
    world: &World,
    entity: acacia_core::Entity,
    owner: acacia_core::Entity,
    slot: acacia_ui_style::PseudoElement,
) -> Option<acacia_ui_style::GeneratedContent> {
    canvas(world, entity)
        .generated
        .get(owner, slot)
        .map(|derived| derived.computed_style.content.clone())
}

/// The text `content` names, as a value to compare a box's content against.
pub fn holds(text: &str) -> Option<acacia_ui_style::GeneratedContent> {
    Some(acacia_ui_style::GeneratedContent::Text(text.to_owned()))
}
