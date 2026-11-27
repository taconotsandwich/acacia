// Copy, cut and paste, and the word steps that pick out what they act on. The
// platform clipboard is asked rather than commanded, so a paste is only half a
// frame's work: these tests drive the request and the answer separately, and
// check that a field which cannot hand its text over does not lose it either.

/// The field's committed text.
pub(in crate::systems) fn field_text(world: &World, entity: acacia_core::Entity, input: u32) -> String {
    canvas(world, entity)
        .direct_text_content(input)
        .unwrap_or_default()
}
