use super::*;

#[test]
fn flex_omits_whitespace_only_anonymous_items() {
    let (world, entity) = input_canvas(
        r#"<style>#row { display:flex; white-space:pre; gap:8px; } #first, #second { width: 50px; }</style>
        <div id="row">
            <label id="first">Name</label>
            <div id="second">Value</div>
        </div>"#,
        640,
        240,
    );
    let state = canvas(&world, entity);
    let row = node_index(&world, entity, "#row");
    let first = node_index(&world, entity, "#first");
    let second = node_index(&world, entity, "#second");
    let views = UIWorldViews::new(&world);
    let [_, a, _, b, _] = views.tree(&state).children(row) else {
        panic!("the content includes the authored whitespace");
    };
    assert_eq!((*a, *b), (first, second));
    let first = state.layout_rect(&world, first).unwrap();
    let second = state.layout_rect(&world, second).unwrap();
    assert_eq!(second.x() - first.x() - first.width(), 8.0);
}
