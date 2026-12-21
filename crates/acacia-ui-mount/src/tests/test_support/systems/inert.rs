//! Inert subtrees (HTML §6.3), driven the ordinary way and read back.

use super::{canvas, input_canvas, node_index, semantics};
use crate::systems::focus::is_focusable;
use crate::systems::hit_test::hit_test_canvas_at;

/// A button with an input stacked over it, the input's wrapper written with
/// `inert` as `written` says.
fn stacked(written: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; }}
#under, #over, #cover {{ position: absolute; left: 0; top: 0; width: 100px; height: 30px; }}
</style></head><body>
<button id="under">Under</button>
<div id="over" {written}><input id="cover" aria-label="Cover"></div>
</body></html>"#
    )
}

/// An inert subtree takes no hit, focus or place in the accessibility tree,
/// so the pointer reaches what lies beneath it. A bare or empty `inert` is
/// on, and only `inert="false"` turns it off.
pub fn an_inert_subtree_takes_no_hit_focus_or_place_in_the_tree() {
    for (written, inert) in [("inert", true), (r#"inert="""#, true), (r#"inert="false""#, false)] {
        let (mut world, entity) = input_canvas(&stacked(written), 200, 100);
        let under = node_index(&world, entity, "#under");
        let cover = node_index(&world, entity, "#cover");
        {
            let state = canvas(&world, entity);
            let views = crate::ecs_dom::UIWorldViews::new(&world);
            let view = views.tree(&state);
            let hit = hit_test_canvas_at(&world, &state, [20.0, 14.0]);
            let reaches = |node: acacia_core::Entity| {
                std::iter::successors(hit, |&walked| view.parent(walked)).any(|walked| walked == node)
            };
            assert_eq!(
                reaches(under),
                inert,
                "{written}: the pointer falls through to the button"
            );
            assert_eq!(reaches(cover), !inert, "{written}: the input takes the pointer");
            assert_eq!(is_focusable(view, cover), !inert, "{written}: the input takes focus");
        }

        let tree = semantics(&mut world, entity);
        let named = |name: &str| tree.iter().any(|node| node.name.as_deref() == Some(name));
        assert_eq!(named("Cover"), !inert, "{written}: the input is in the tree");
        assert!(named("Under"), "{written}: the button beneath stays in the tree");
    }
}
