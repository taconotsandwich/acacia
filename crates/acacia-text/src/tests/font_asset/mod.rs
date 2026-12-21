use crate::FontStyle;
use crate::engine::{FontState, font_from_bytes, font_text_attributes};
use crate::font_system::font_style_of_face;

#[test]
fn font_rejects_invalid_bytes() {
    assert!(font_from_bytes(b"not a font").is_err());
}

#[test]
fn font_preserves_bytes_and_family_used_by_the_shared_shaper() {
    let bytes = include_bytes!("../../../fonts/JetBrainsMono-Regular.ttf");
    let font = font_from_bytes(bytes).unwrap();
    let state = FontState::of(&font);
    assert_eq!(state.bytes, bytes);
    let mut system = crate::FontSystem::new();
    system.register_font_data(state.bytes.clone());
    assert!(system.resolve_family_name(font.family()).is_some());
}

#[test]
fn typed_fonts_select_their_real_faces_within_one_family() {
    let fonts = [
        font_from_bytes(include_bytes!("../fixtures/font-face/NotoSerif-Regular.ttf")).unwrap(),
        font_from_bytes(include_bytes!("../fixtures/font-face/NotoSerif-BoldItalic.ttf")).unwrap(),
    ];
    assert_eq!(fonts[0].family(), fonts[1].family());
    assert_eq!(
        (fonts[0].weight(), FontState::of(&fonts[0]).style),
        (400, FontStyle::Normal)
    );
    assert_eq!(
        (fonts[1].weight(), FontState::of(&fonts[1]).style),
        (700, FontStyle::Italic)
    );
    let mut system = crate::FontSystem::new();
    for font in &fonts {
        system.register_font_data(FontState::of(font).bytes.clone());
    }
    let mut selected_faces = Vec::new();
    for font in &fonts {
        let mut shaper = crate::TextShaper::new(&mut system, 24.0, 28.0);
        let shaped = shaper.shape(
            &mut system,
            &crate::PreparedText::verbatim("Ag"),
            font_text_attributes(font),
            f32::INFINITY,
        );
        assert_eq!(shaped.lines[0].glyphs.len(), 2);
        let mut selected = None;
        let state = FontState::of(font);
        for glyph in &shaped.lines[0].glyphs {
            let face = system.inner_mut().db().face(glyph.font_id).unwrap();
            assert_eq!(face.families[0].0, state.family);
            assert_eq!(face.weight.0, state.weight);
            assert_eq!(font_style_of_face(face.style), state.style);
            assert_eq!(face.stretch, state.stretch);
            assert!(!glyph.cache_key_flags.contains(cosmic_text::CacheKeyFlags::FAKE_ITALIC));
            selected = Some(face.id);
        }
        selected_faces.push(selected.unwrap());
    }
    assert_ne!(selected_faces[0], selected_faces[1]);
}
