//! The marker strip, on an unsorted document: what a gesture does to which marker.

use acacia_audio::engine::Validate;
use acacia_audio::{AudioEventDefinition, Marker};
use acacia_audio_effects::CurveShape;
use acacia_editor_rs::{CurveDomain, CurveEditor, CurvePoint};

use super::super::marker_strip::{MarkerDomain, marker_curve, write_points};
use super::{event_playing, parse};
use crate::curve::curve_surface;

fn event(markers: &[(f32, &str)]) -> AudioEventDefinition {
    let mut event = parse(&event_playing("one"));
    event.timeline.markers = markers
        .iter()
        .map(|(position_seconds, name)| Marker {
            name: (*name).to_owned(),
            position_seconds: *position_seconds,
        })
        .collect();
    event
}

fn editor(event: &AudioEventDefinition) -> CurveEditor<MarkerDomain> {
    let (domain, points) = marker_curve(event).unwrap();
    CurveEditor::new(curve_surface::<MarkerDomain>(), domain, points).unwrap()
}

fn positions(event: &AudioEventDefinition) -> Vec<(&str, f32)> {
    event
        .timeline
        .markers
        .iter()
        .map(|marker| (marker.name.as_str(), marker.position_seconds))
        .collect()
}

#[test]
fn a_drag_moves_the_marker_it_held_and_no_other() {
    // Document order is not position order: the first point is the second marker.
    let mut event = event(&[(0.6, "chorus"), (0.1, "intro")]);
    let mut strip = editor(&event);
    assert!(strip.press_point(0, [40.0, 24.0]));
    // However far a hand wanders up the lane, the marker stays on its one line.
    for (x, y) in [(50.0, 0.0), (60.0, 48.0), (80.0, -100.0)] {
        assert!(strip.drag_to([x, y]));
        assert!(strip.points().iter().all(|point| point.y == 0.0));
    }
    let edit = strip.release().expect("the drag moved the marker");
    write_points(&mut event, &edit.previous, &edit.points).unwrap();
    assert_eq!(positions(&event), [("chorus", 0.6), ("intro", 0.2)]);
    event.validate().unwrap();
}

#[test]
fn an_inserted_marker_goes_last_under_a_fresh_name_so_no_index_moves() {
    let mut event = event(&[(0.6, "chorus"), (0.1, "marker-3")]);
    let mut strip = editor(&event);
    assert!(strip.press_insert(0, [140.0, 24.0]));
    let edit = strip.release().expect("the press made a marker");
    write_points(&mut event, &edit.previous, &edit.points).unwrap();
    assert_eq!(event.timeline.markers.len(), 3);
    assert_eq!(event.timeline.markers[0].name, "chorus");
    assert_eq!(event.timeline.markers[1].name, "marker-3");
    assert_eq!(event.timeline.markers[2].name, "marker-4");
    let at = event.timeline.markers[2].position_seconds;
    assert!(at > 0.1 && at < 0.6, "{at}");
    event.validate().unwrap();
}

#[test]
fn a_deleted_point_takes_the_marker_it_showed() {
    let mut event = event(&[(0.6, "chorus"), (0.1, "intro"), (0.3, "bridge")]);
    let mut strip = editor(&event);
    strip.select(Some(1)).unwrap();
    let edit = strip.delete_selected().expect("a point to delete");
    write_points(&mut event, &edit.previous, &edit.points).unwrap();
    assert_eq!(positions(&event), [("chorus", 0.6), ("intro", 0.1)]);

    // The last point in the lane is the last in position, not in the document.
    let mut strip = editor(&event);
    strip.select(Some(1)).unwrap();
    let edit = strip.delete_selected().expect("a point to delete");
    write_points(&mut event, &edit.previous, &edit.points).unwrap();
    assert_eq!(positions(&event), [("intro", 0.1)]);
}

#[test]
fn what_the_strip_cannot_hold_stays_in_the_rows() {
    let empty = event(&[]);
    assert!(marker_curve(&empty).is_none());

    let twins = event(&[(0.1, "a"), (0.1, "b")]);
    let (domain, points) = marker_curve(&twins).unwrap();
    assert!(CurveEditor::new(curve_surface::<MarkerDomain>(), domain, points).is_err());
}

#[test]
fn the_lane_runs_past_the_last_marker() {
    let (domain, _) = marker_curve(&event(&[(0.1, "a")])).unwrap();
    assert_eq!(domain.x_axis().range, [0.0, 1.0]);
    let (domain, _) = marker_curve(&event(&[(4.0, "a"), (1.0, "b")])).unwrap();
    assert_eq!(domain.x_axis().range, [0.0, 5.0]);
}

#[test]
fn a_gesture_refused_by_a_changed_document_writes_nothing() {
    let mut event = event(&[(0.1, "a")]);
    let before = event.clone();
    let stale = [
        CurvePoint::new(0.1, 0.0, CurveShape::Constant),
        CurvePoint::new(0.2, 0.0, CurveShape::Constant),
    ];
    assert!(write_points(&mut event, &stale, &stale).is_err());
    assert_eq!(event, before);
}
