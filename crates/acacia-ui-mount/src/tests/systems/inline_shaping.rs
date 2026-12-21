//! Where text that continues across the edge of an inline box shapes as one
//! run (CSS Text 3 §7.3). The probe is the test font's `==` ligature: it
//! forms only when both signs are shaped together.

use super::*;

/// The glyphs a line holding `markup` shapes to, in source order.
fn line_glyphs(markup: &str) -> Vec<u16> {
    let (world, entity) = input_canvas(
        &format!(
            "<style>
                html, body {{ margin: 0; }}
                #line {{ width: 300px; font-size: 16px; line-height: 20px; }}
                .pad {{ padding-left: 2px; }}
                .red {{ color: red; }}
                .big {{ font-size: 20px; }}
                .wide {{ letter-spacing: 1px; }}
                .bold {{ font-weight: 700; }}
            </style>
            <div id=\"line\">{markup}</div>"
        ),
        320,
        100,
    );
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let mut glyphs = Vec::new();
    let mut pending = vec![node_index(&world, entity, "#line")];
    while let Some(node) = pending.pop() {
        if let Some(shape) = view.shaped_text(node) {
            glyphs.extend(
                shape
                    .lines
                    .iter()
                    .flat_map(|line| line.glyphs.iter())
                    .map(|glyph| glyph.glyph_id),
            );
        }
        pending.extend(view.children(node).iter().copied().rev());
    }
    glyphs
}

#[test]
fn a_box_that_changes_only_the_colour_shapes_with_the_text_around_it() {
    let whole = line_glyphs("a==b");
    let broken = line_glyphs(r#"a=<span class="pad">=</span>b"#);
    assert_ne!(whole, broken, "the signs ligate only when shaped together");
    assert_eq!(line_glyphs(r#"a=<span class="red">=</span>b"#), whole);
}

#[test]
fn an_edged_box_breaks_shaping_only_at_its_own_edges() {
    assert_eq!(
        line_glyphs(r#"<span class="pad">x</span>a=<span class="red">=</span>b"#),
        line_glyphs(r#"<span class="pad">x</span>a==b"#),
    );
}

#[test]
fn a_change_of_font_size_letter_spacing_or_weight_breaks_shaping_as_an_edge_does() {
    let broken = line_glyphs(r#"a=<span class="pad">=</span>b"#);
    for class in ["big", "wide", "bold"] {
        assert_eq!(
            line_glyphs(&format!(r#"a=<span class="{class}">=</span>b"#)),
            broken,
            "a .{class} box"
        );
    }
}
