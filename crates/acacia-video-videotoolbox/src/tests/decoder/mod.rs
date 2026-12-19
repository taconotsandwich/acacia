use acacia_video::FrameColor;

use super::*;

#[test]
fn the_seventeenth_output_releases_the_earliest_presentation_time() {
    let mut frames = (0..=REORDER_DEPTH)
        .map(|arrival| QueuedFrame {
            frame: raw_frame((REORDER_DEPTH - arrival) as f64),
            arrival: arrival as u64,
        })
        .collect::<Vec<_>>();

    assert!(!reorder_can_emit(Feeding::Packets, REORDER_DEPTH));
    assert!(reorder_can_emit(Feeding::Packets, frames.len()));
    let earliest = frames.swap_remove(earliest_index(&frames).expect("a buffered frame"));
    assert_eq!(earliest.frame.pts, Some(0.0));
}

fn raw_frame(pts: f64) -> RawFrame {
    RawFrame {
        payload: acacia_video::FramePayload::Yuv420Planar(acacia_video::Yuv420Planes {
            y: Vec::new(),
            u: Vec::new(),
            v: Vec::new(),
            y_stride: 0,
            uv_stride: 0,
        }),
        width: 0,
        height: 0,
        color: FrameColor::default(),
        pts: Some(pts),
        duration: Some(1.0),
    }
}
