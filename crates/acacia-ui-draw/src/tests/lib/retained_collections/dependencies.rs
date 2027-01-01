use super::*;
fn styled(work: Vec<Work>) -> Vec<Entity> {
    work.into_iter()
        .filter_map(|work| match work {
            Work::Style(node) => Some(node),
            _ => None,
        })
        .collect()
}

#[test]
fn streaming_without_structural_readers_restyles_only_the_recycled_copy() {
    let markup = MARKUP
        .replace(".bar:nth-child(even) { border-top-width:1px; }", "")
        .replace(".bar + .bar { color:green; }", "");
    let (mut world, entity) = fixture_with(&markup, 600);
    replace_oldest(&mut world, entity, 0, 600);
    let fresh = {
        let state = canvas(&world, entity);
        state.resolve(&world, item(&world, &state, 600)).unwrap()
    };
    settle(&mut world);
    assert_eq!(
        styled(take()),
        vec![fresh],
        "only the newly spawned row has changed style inputs"
    );
}

#[test]
fn a_reorder_restyles_only_copies_whose_structural_answers_flip() {
    let (mut world, entity) = fixture(6);
    let mut expected = {
        let state = canvas(&world, entity);
        [4, 5]
            .map(|key| state.resolve(&world, item(&world, &state, key)).unwrap())
            .to_vec()
    };
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::apply_presentation_collection_diff(
            world,
            state,
            collection(),
            &[UICollectionChange::Move {
                key: key(5),
                after: Some(key(3)),
            }],
        )
        .unwrap();
    });
    settle(&mut world);
    let mut actual = styled(take());
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected, "unchanged sibling answers keep their resolved styles");
}

pub(super) const OUTSIDE: &str = r#"<!DOCTYPE html><html><head><style>
html,body { margin:0; width:100%; height:100%; }
#chart { width:120px; display:flex; }
.bar { width:20px; height:20px; }
#chart:empty + #inspector { color:red; --tone:red; }
#chart:not(:empty) + #inspector { color:blue; --tone:blue; }
#reader { background-color:var(--tone); }
#pinned { color:green; --tone:green; }
</style><template name="bar"><div class="bar" id="bar" acacia-item-key="$key"></div></template></head><body>
<div id="chart" acacia-items="frames" acacia-item-template="bar"></div>
<div id="inspector"><span id="reader"><span id="inherited">reader</span></span>
<span id="pinned"><span id="shielded">shielded</span></span></div>
<div id="hierarchy">unrelated</div></body></html>"#;

#[test]
fn structural_negation_reaches_outside_siblings_and_inherited_readers() {
    let (mut world, entity) = fixture_with(OUTSIDE, 0);
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::replace_presentation_collection(world, state, collection(), vec![record(1)]).unwrap();
    });
    settle(&mut world);
    let inherited = node_index(&world, entity, "#inherited");
    let reader = node_index(&world, entity, "#reader");
    let shielded = node_index(&world, entity, "#shielded");
    let state = canvas(&world, entity);
    let color = state.style(&world, inherited).color;
    assert_eq!(
        [color.r(), color.g(), color.b()],
        [0.0, 0.0, 1.0],
        "the changed sibling's color reaches its text"
    );
    let background = state.style(&world, reader).background_color;
    assert_eq!(
        [background.r(), background.g(), background.b()],
        [0.0, 0.0, 1.0],
        "custom-property inheritance crosses intermediate nodes"
    );
    let work = styled(take());
    assert!(
        !work.contains(&shielded),
        "an explicit inherited value ends propagation"
    );
}

#[test]
fn structural_style_changes_settle_container_query_readers_in_the_same_frame() {
    let markup = OUTSIDE.replace(
        "#reader { background-color:var(--tone); }",
        r#"
        #inspector { container-type:inline-size; width:80px; }
        #chart:not(:empty) + #inspector { width:180px; }
        #reader { display:inline-block; width:10px; height:10px; }
        @container (min-width:100px) { #reader { width:90px; } }
    "#,
    );
    let (mut world, entity) = fixture_with(&markup, 0);
    let reader = node_index(&world, entity, "#reader");
    assert_eq!(
        canvas(&world, entity).layout_rect(&world, reader).unwrap().width(),
        10.0
    );
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::replace_presentation_collection(world, state, collection(), vec![record(1)]).unwrap();
    });
    settle(&mut world);
    assert_eq!(
        canvas(&world, entity).layout_rect(&world, reader).unwrap().width(),
        90.0,
        "the container rule reads the box shown in this frame"
    );
}
