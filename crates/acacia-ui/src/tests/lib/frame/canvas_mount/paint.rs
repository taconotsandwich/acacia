// A mounted canvas is drawn by its host: in the host's batches, at the
// element, inside every clip the host has open there and under everything
// the host draws after it.

use super::*;
use acacia_ui_paint::BatchKind;

/// The fill of the mounted document's `#fill`, in the linear form paint
/// hands the GPU.
const FILL: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
/// The fill of the host's `#cover`, drawn after the panel.
pub(super) const COVER: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// One solid fill of `color` the frame drew, with the flat map its batch is
/// drawn through as the `[a, b, c, d, tx, ty]` it is.
#[derive(Debug, PartialEq)]
pub(super) struct Fill {
    pub(super) batch: usize,
    pub(super) transform: Option<[f32; 6]>,
    pub(super) clip: Option<[f32; 4]>,
    pub(super) rect: [f32; 4],
}

pub(super) fn fills(world: &World, color: [f32; 4]) -> Vec<Fill> {
    let list = world.resource::<UiDrawList>();
    let list: &UiDrawList = &list;
    list.batches
        .iter()
        .enumerate()
        .filter(|(_, batch)| batch.kind == BatchKind::Rect)
        .flat_map(|(index, batch)| {
            let start = batch.instance_start as usize;
            let end = start + batch.instance_count as usize;
            list.rect_instances[start..end]
                .iter()
                .filter(move |rect| rect.color == color && rect.border_widths == [0.0; 4])
                .map(move |rect| Fill {
                    batch: index,
                    transform: batch.transform.map(|matrix| {
                        acacia_ui_style::Transform::from_matrix(matrix)
                            .affine()
                            .expect("a mounted canvas here is drawn flat")
                    }),
                    clip: list.clips.rect(batch.clip),
                    rect: [
                        rect.position[0],
                        rect.position[1],
                        rect.size[0],
                        rect.size[1],
                    ],
                })
        })
        .collect()
}

/// The batches `canvas`'s overlay entry draws.
pub(super) fn entry_batches(world: &World, canvas: acacia_core::Entity) -> std::ops::Range<usize> {
    let list = world.resource::<UiOverlayDrawList>();
    let entry = list
        .entries
        .iter()
        .find(|entry| entry.entity == canvas)
        .expect("the canvas draws an entry");
    entry.batch_start..entry.batch_start + entry.batch_count
}

#[test]
fn a_mounted_canvas_is_drawn_in_its_hosts_batches_at_its_element() {
    let (mut world, host) = host_world();
    let panel = element(&world, host, "panel");
    mount_child(&mut world, host, panel);

    let drawn = fills(&world, FILL);
    assert_eq!(
        drawn.len(),
        1,
        "the mounted document is drawn once: {drawn:?}"
    );
    let fill = &drawn[0];
    assert!(entry_batches(&world, host).contains(&fill.batch));
    assert_eq!(
        fill.rect,
        [0.0, 0.0, 376.0, 276.0],
        "the mounted document is built in its own canvas space"
    );
    assert_eq!(
        fill.transform,
        Some([1.0, 0.0, 0.0, 1.0, 92.0, 72.0]),
        "and drawn at the content box of its element"
    );
    assert_eq!(fill.clip, Some([92.0, 72.0, 376.0, 276.0]));
}

#[test]
fn a_mounted_canvas_is_drawn_under_what_its_host_draws_after_the_element() {
    let (mut world, host) = host_world();
    let panel = element(&world, host, "panel");
    mount_child(&mut world, host, panel);

    let fill = fills(&world, FILL);
    let cover = fills(&world, COVER);
    assert_eq!((fill.len(), cover.len()), (1, 1));
    assert!(
        fill[0].batch < cover[0].batch,
        "the host's later sibling is drawn over the mounted canvas"
    );
    assert_eq!(cover[0].transform, None);
}

#[test]
fn a_mounted_canvas_is_clipped_by_what_clips_its_element() {
    let (mut world, host) = host_world();
    let inner = element(&world, host, "inner");
    mount_child(&mut world, host, inner);

    // `#inner` is 60 tall at 80 in a scroller 100 tall, so 20 of it shows.
    let fill = fills(&world, FILL);
    assert_eq!(fill.len(), 1);
    assert_eq!(fill[0].transform, Some([1.0, 0.0, 0.0, 1.0, 600.0, 80.0]));
    assert_eq!(fill[0].clip, Some([600.0, 80.0, 100.0, 20.0]));

    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(host).expect("host mounted");
        let scroller = state.dom().query_selector("#scroller").expect("scroller");
        state.nodes[scroller as usize].scroll_offset = [0.0, 30.0];
    }
    frame(&mut world);
    let fill = fills(&world, FILL);
    assert_eq!(fill[0].transform, Some([1.0, 0.0, 0.0, 1.0, 600.0, 50.0]));
    assert_eq!(fill[0].clip, Some([600.0, 50.0, 100.0, 50.0]));
}

#[test]
fn a_canvas_mounted_at_a_hidden_element_is_not_drawn() {
    let (mut world, host) = host_world();
    let veiled = element(&world, host, "veiled");
    let child = mount_child(&mut world, host, veiled);
    assert_eq!(
        layout_size(&world, child),
        Some([40.0, 40.0]),
        "a hidden element still has its box"
    );
    assert_eq!(fills(&world, FILL), Vec::new(), "but shows nothing in it");
}
