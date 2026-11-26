use super::*;

#[test]
fn a_row_of_boxes_mounts_no_node_for_the_indentation_between_them() {
    let (world, entity) = input_canvas(
        r#"<style>#row { display:flex; }</style>
        <div id="row">
            <label>Name</label>
            <div>Value</div>
        </div>"#,
        640,
        240,
    );
    let row = node_index(&world, entity, "#row");
    assert_eq!(canvas(&world, entity).dom().node(row).children.len(), 2);
}
