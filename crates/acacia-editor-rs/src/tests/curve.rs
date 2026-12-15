use crate::{CurveAxis, CurveDomain, CurveEditKind, CurveEditor, CurvePoint, CurveSurface};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Linear,
    Hold,
}

/// Ten seconds wide and from -1 to 1 tall, on a half-second and a tenth grid.
struct Envelope {
    min_points: usize,
}

impl CurveDomain for Envelope {
    type Interpolation = Shape;

    fn x_axis(&self) -> CurveAxis {
        CurveAxis::new([0.0, 10.0], "s").with_snap(0.5)
    }

    fn y_axis(&self) -> CurveAxis {
        CurveAxis::new([-1.0, 1.0], "gain").with_snap(0.1)
    }

    fn interpolations(&self) -> &[Shape] {
        &[Shape::Linear, Shape::Hold]
    }

    fn sample(&self, points: &[CurvePoint<Shape>], x: f64) -> f64 {
        let after = points.partition_point(|point| point.x <= x);
        match (after.checked_sub(1).map(|index| points[index]), points.get(after)) {
            (None, _) => points[0].y,
            (Some(point), None) => point.y,
            (Some(point), Some(_)) if point.interpolation == Shape::Hold => point.y,
            (Some(point), Some(next)) => point.y + (next.y - point.y) * (x - point.x) / (next.x - point.x),
        }
    }

    fn min_points(&self) -> usize {
        self.min_points
    }
}

fn point(x: f64, y: f64) -> CurvePoint<Shape> {
    CurvePoint::new(x, y, Shape::Linear)
}

fn surface(capacity: usize) -> CurveSurface {
    CurveSurface {
        id: "env".into(),
        size: [100.0, 100.0],
        capacity,
        handle: 10.0,
    }
}

/// Ten pixels per second and fifty per unit of gain.
fn editor(points: Vec<CurvePoint<Shape>>) -> CurveEditor<Envelope> {
    CurveEditor::new(surface(6), Envelope { min_points: 2 }, points).unwrap()
}

fn three() -> Vec<CurvePoint<Shape>> {
    vec![point(0.0, 0.0), point(5.0, 0.5), point(10.0, 0.0)]
}

#[test]
fn a_curve_the_control_cannot_hold_is_refused() {
    let new = |points| CurveEditor::new(surface(3), Envelope { min_points: 2 }, points);
    assert!(new(vec![point(0.0, 0.0)]).is_err(), "below the floor");
    assert!(new(vec![point(0.0, 0.0), point(11.0, 0.0)]).is_err(), "past x");
    assert!(new(vec![point(0.0, 0.0), point(1.0, 2.0)]).is_err(), "past y");
    assert!(new(vec![point(1.0, 0.0), point(1.0, 1.0)]).is_err(), "not rising");
    assert!(new(vec![point(0.0, 0.0), point(1.0, f64::NAN)]).is_err(), "not finite");
    assert!(
        new(vec![point(0.0, 0.0), point(1.0, 0.0), point(2.0, 0.0), point(3.0, 0.0)]).is_err(),
        "more than the document's pool"
    );
}

#[test]
fn one_drag_is_one_edit_holding_both_curves() {
    let mut editor = editor(three());
    assert!(editor.press_point(1, [50.0, 25.0]));
    assert_eq!(editor.selected(), Some(1));
    for travel in 1..30 {
        editor.drag_to([50.0 + travel as f32, 25.0]);
    }
    assert_eq!(editor.committed(), three(), "the document has seen nothing");

    let edit = editor.release().expect("the curve changed");
    assert_eq!(edit.kind, CurveEditKind::Move);
    assert_eq!(edit.previous, three());
    assert_eq!(edit.points[1], point(8.0, 0.5), "29 px at 10 px/s, on the grid");
    assert_eq!(editor.points(), edit.points);
    assert_eq!(editor.release(), None, "a gesture ends once");
    assert!(!editor.drag_to([0.0, 0.0]), "nothing is held after release");
}

#[test]
fn a_press_that_does_not_move_changes_nothing_even_off_the_grid() {
    let points = vec![point(0.0, 0.0), point(3.21, 0.123), point(10.0, 0.0)];
    let mut editor = editor(points.clone());
    assert!(editor.press_point(1, [32.0, 44.0]));
    assert!(!editor.drag_to([32.0, 44.0]));
    assert_eq!(editor.release(), None);
    assert_eq!(editor.points(), points);
}

#[test]
fn an_axis_the_pointer_did_not_travel_keeps_its_value() {
    let mut editor = editor(vec![point(0.0, 0.0), point(3.21, 0.123), point(10.0, 0.0)]);
    editor.press_point(1, [32.0, 44.0]);
    editor.drag_to([52.0, 44.0]);
    assert_eq!(editor.points()[1], point(5.0, 0.123));
}

#[test]
fn snapping_lands_on_the_grid_until_it_is_turned_off() {
    let mut snapped = editor(three());
    snapped.press_point(1, [50.0, 25.0]);
    snapped.drag_to([53.0, 22.0]);
    assert_eq!(snapped.points()[1].x, 5.5);
    assert!((snapped.points()[1].y - 0.6).abs() < 1e-9);

    let mut free = editor(three());
    free.set_snapping(false);
    free.press_point(1, [50.0, 25.0]);
    free.drag_to([53.0, 22.0]);
    assert!((free.points()[1].x - 5.3).abs() < 1e-6);
    assert!((free.points()[1].y - 0.56).abs() < 1e-6);
}

#[test]
fn a_point_stays_inside_the_axes_and_between_its_neighbors() {
    let mut editor = editor(three());
    editor.press_point(1, [50.0, 25.0]);
    editor.drag_to([500.0, 25.0]);
    assert_eq!(editor.points()[1].x, 9.5, "one grid step short of the next");
    editor.drag_to([-500.0, 25.0]);
    assert_eq!(editor.points()[1].x, 0.5, "one grid step past the previous");
    editor.drag_to([50.0, -500.0]);
    assert_eq!(editor.points()[1].y, 1.0);
    editor.drag_to([50.0, 500.0]);
    assert_eq!(editor.points()[1].y, -1.0);
    editor.release().unwrap();

    editor.press_point(2, [100.0, 50.0]);
    editor.drag_to([500.0, 50.0]);
    assert_eq!(editor.points()[2].x, 10.0, "the last point stops at the axis");
}

#[test]
fn cancel_restores_the_curve_and_selection_the_gesture_began_on() {
    let mut editor = editor(three());
    editor.select(Some(2)).unwrap();
    editor.press_point(1, [50.0, 25.0]);
    editor.drag_to([70.0, 10.0]);
    assert_ne!(editor.points(), three());

    assert!(editor.cancel());
    assert_eq!(editor.points(), three());
    assert_eq!(editor.selected(), Some(2));
    assert!(!editor.is_dragging());
    assert_eq!(editor.release(), None, "a cancelled gesture has no edit left");
    assert!(!editor.cancel(), "there is nothing left to cancel");
}

#[test]
fn inserting_keeps_the_curve_until_the_point_is_dragged_and_is_one_edit() {
    let mut editor = editor(three());
    assert!(editor.press_insert(0, [25.0, 37.5]));
    assert_eq!(editor.selected(), Some(1));
    assert_eq!(editor.points().len(), 4);
    assert_eq!(editor.points()[1], point(2.5, 0.25), "on the line as it stood");
    for x in [0.0, 1.0, 2.5, 4.0, 7.5] {
        let before = editor.domain().sample(editor.committed(), x);
        assert!(
            (editor.sample(x) - before).abs() < 1e-9,
            "the inserted point does not bend the curve at {x}"
        );
    }

    editor.drag_to([25.0, 25.0]);
    let edit = editor.release().expect("insertion changed the curve");
    assert_eq!(edit.kind, CurveEditKind::Insert);
    assert_eq!(edit.previous, three());
    assert_eq!(edit.points.len(), 4);
    assert_eq!(edit.points[1].x, 2.5);
    assert!((edit.points[1].y - 0.5).abs() < 1e-9);
}

#[test]
fn inserting_then_cancelling_takes_the_point_away() {
    let mut editor = editor(three());
    editor.press_insert(1, [75.0, 37.5]);
    assert_eq!(editor.points().len(), 4);
    editor.cancel();
    assert_eq!(editor.points(), three());
    assert_eq!(editor.selected(), None);
}

#[test]
fn insertion_stops_at_the_pool_and_past_the_last_span() {
    let points = vec![point(0.0, 0.0), point(5.0, 0.0), point(10.0, 0.0)];
    let mut full = CurveEditor::new(surface(3), Envelope { min_points: 2 }, points).unwrap();
    assert!(!full.can_insert());
    assert!(!full.press_insert(0, [0.0, 0.0]));
    assert_eq!(full.points().len(), 3);

    let mut roomy = editor(three());
    assert!(!roomy.press_insert(2, [0.0, 0.0]), "no span after the last point");
    assert!(!roomy.is_dragging());
}

#[test]
fn deleting_stops_at_the_floor_and_moves_the_selection_along() {
    let mut editor = editor(three());
    assert_eq!(editor.delete_selected(), None, "nothing selected");
    editor.select(Some(2)).unwrap();
    let edit = editor.delete_selected().expect("above the floor");
    assert_eq!(edit.kind, CurveEditKind::Delete);
    assert_eq!(edit.previous, three());
    assert_eq!(edit.points, [point(0.0, 0.0), point(5.0, 0.5)]);
    assert_eq!(editor.selected(), Some(1));
    assert_eq!(editor.delete_selected(), None, "at the floor");
    assert_eq!(editor.points().len(), 2);
}

#[test]
fn a_gesture_holds_the_curve_against_other_edits() {
    let mut editor = editor(three());
    editor.press_point(1, [50.0, 25.0]);
    assert_eq!(editor.delete_selected(), None);
    assert_eq!(editor.set_interpolation(Shape::Hold), Ok(None));
    assert!(!editor.press_point(0, [0.0, 0.0]));
    assert!(!editor.press_insert(0, [0.0, 0.0]));
    assert_eq!(editor.points(), three());
}

#[test]
fn interpolation_is_an_edit_only_when_it_changes_anything() {
    let mut editor = editor(three());
    assert_eq!(editor.set_interpolation(Shape::Hold), Ok(None), "no selection");
    editor.select(Some(0)).unwrap();
    assert_eq!(editor.set_interpolation(Shape::Linear), Ok(None), "already so");

    let edit = editor.set_interpolation(Shape::Hold).unwrap().unwrap();
    assert_eq!(edit.kind, CurveEditKind::Interpolation);
    assert_eq!(edit.points[0].interpolation, Shape::Hold);
    assert_eq!(editor.sample(2.5), 0.0, "the domain's evaluation decides");
}

/// A domain whose runtime has one interpolation per curve writes every point.
struct WholeCurve;

impl CurveDomain for WholeCurve {
    type Interpolation = Shape;

    fn x_axis(&self) -> CurveAxis {
        CurveAxis::new([0.0, 1.0], "")
    }

    fn y_axis(&self) -> CurveAxis {
        CurveAxis::new([0.0, 1.0], "")
    }

    fn interpolations(&self) -> &[Shape] {
        &[Shape::Linear]
    }

    fn sample(&self, points: &[CurvePoint<Shape>], _: f64) -> f64 {
        points[0].y
    }

    fn set_interpolation(&self, points: &mut [CurvePoint<Shape>], _: usize, shape: Shape) {
        points.iter_mut().for_each(|point| point.interpolation = shape);
    }
}

#[test]
fn the_domain_decides_what_interpolations_exist_and_what_they_reach() {
    let held = |x| CurvePoint::new(x, 0.0, Shape::Hold);
    assert!(
        CurveEditor::new(surface(4), WholeCurve, vec![held(0.0), held(1.0)]).is_err(),
        "a point may not hold what the domain does not offer"
    );

    let points = vec![point(0.0, 0.0), point(1.0, 0.0)];
    let mut editor = CurveEditor::new(surface(4), WholeCurve, points).unwrap();
    editor.select(Some(0)).unwrap();
    assert!(editor.set_interpolation(Shape::Hold).is_err());
    assert_eq!(editor.points()[1].interpolation, Shape::Linear);
}

#[test]
fn display_zoom_and_pan_change_pixels_and_never_values() {
    let mut editor = editor(three());
    assert_eq!(editor.view().to_pixel(5.0, 0.5), [50.0, 25.0]);

    editor.zoom(2.0).unwrap();
    assert_eq!(editor.points(), three(), "zooming reaches no value");
    assert_eq!(editor.view().visible(), ([2.5, 7.5], [-0.5, 0.5]));
    assert_eq!(editor.view().to_pixel(5.0, 0.5), [50.0, 0.0]);

    editor.pan([10.0, 0.0]);
    assert_eq!(editor.points(), three(), "panning reaches no value");
    assert_eq!(editor.view().visible().0, [2.0, 7.0], "20 px/s, so half a second");

    editor.zoom(0.25).unwrap();
    assert_eq!(
        editor.view().visible(),
        ([0.0, 10.0], [-1.0, 1.0]),
        "the view stops at the axes"
    );
    assert!(editor.zoom(0.0).is_err());
    assert!(editor.zoom(f64::NAN).is_err());
}

/// Six pixels at a time over this view rounds a little off its span each step.
#[test]
fn a_view_panned_in_small_steps_still_reaches_the_ends_of_its_axes() {
    struct Seconds;
    impl CurveDomain for Seconds {
        type Interpolation = Shape;
        fn x_axis(&self) -> CurveAxis {
            CurveAxis::new([0.0, 4.0], "s")
        }
        fn y_axis(&self) -> CurveAxis {
            CurveAxis::new([-1.0, 1.0], "")
        }
        fn interpolations(&self) -> &[Shape] {
            &[Shape::Linear]
        }
        fn sample(&self, points: &[CurvePoint<Shape>], _: f64) -> f64 {
            points[0].y
        }
    }
    let open = || {
        let surface = CurveSurface {
            size: [400.0, 200.0],
            ..surface(4)
        };
        CurveEditor::new(surface, Seconds, vec![point(0.0, 0.0), point(4.0, 0.0)]).unwrap()
    };
    let whole = open();

    let mut panned = open();
    panned.zoom(2.0).unwrap();
    for _ in 0..5 {
        panned.pan([6.0, 0.0]);
    }
    panned.zoom(0.5).unwrap();
    assert_eq!(panned.view().visible(), whole.view().visible());
    assert_eq!(panned.line_path(), whole.line_path());

    panned.zoom(2.0).unwrap();
    for _ in 0..200 {
        panned.pan([-6.0, 0.0]);
    }
    assert_eq!(panned.view().visible().0[1], 4.0, "the last key stays in view");
    for _ in 0..200 {
        panned.pan([6.0, 0.0]);
    }
    assert_eq!(panned.view().visible().0[0], 0.0, "and so does the first");
}

#[test]
fn the_same_travel_at_twice_the_zoom_is_half_the_change() {
    let travel = |zoom: f64| {
        let mut editor = editor(three());
        editor.set_snapping(false);
        editor.zoom(zoom).unwrap();
        editor.press_point(1, [50.0, 25.0]);
        editor.drag_to([70.0, 25.0]);
        editor.points()[1].x - 5.0
    };
    assert!((travel(1.0) - 2.0).abs() < 1e-9);
    assert!((travel(2.0) - 1.0).abs() < 1e-9);
}

#[test]
fn the_view_survives_a_range_that_does_not_round_evenly() {
    struct Uneven;
    impl CurveDomain for Uneven {
        type Interpolation = Shape;
        fn x_axis(&self) -> CurveAxis {
            CurveAxis::new([0.1, 0.7], "")
        }
        fn y_axis(&self) -> CurveAxis {
            CurveAxis::new([0.1, 0.7], "")
        }
        fn interpolations(&self) -> &[Shape] {
            &[Shape::Linear]
        }
        fn sample(&self, points: &[CurvePoint<Shape>], _: f64) -> f64 {
            points[0].y
        }
    }
    let points = vec![point(0.1, 0.1), point(0.7, 0.7)];
    let mut editor = CurveEditor::new(surface(4), Uneven, points).unwrap();
    for factor in [0.5, 1.0, 1.7, 0.3, 4096.0, 0.0001] {
        editor.zoom(factor).unwrap();
        editor.pan([1e6, -1e6]);
        editor.pan([-1e6, 1e6]);
        let (x, y) = editor.view().visible();
        for [low, high] in [x, y] {
            assert!(low >= 0.1 && low < high, "{low}..{high}");
        }
    }
}

fn line(path: &str) -> Vec<[f32; 2]> {
    let mut words = path.split_whitespace();
    let mut parsed = vec![];
    while let Some(verb) = words.next() {
        assert!(matches!(verb, "M" | "L"), "{verb}");
        parsed.push([
            words.next().unwrap().parse().unwrap(),
            words.next().unwrap().parse().unwrap(),
        ]);
    }
    parsed
}

#[test]
fn the_line_draws_what_the_domain_evaluates_at_every_column_and_key() {
    let points = vec![point(0.0, 0.0), point(3.33, 0.7), point(10.0, -0.25)];
    let mut editor = editor(points);
    editor.select(Some(1)).unwrap();
    for zoom in [1.0, 3.0] {
        editor.zoom(zoom).unwrap();
        let drawn = line(&editor.line_path());
        assert!(drawn.len() >= 51, "one step in two pixels: {}", drawn.len());
        assert!(drawn.windows(2).all(|pair| pair[0][0] <= pair[1][0]));
        let ([low, high], _) = editor.view().visible();
        for [px, py] in &drawn {
            let x = low + (high - low) * f64::from(*px) / 100.0;
            let expected = editor.view().to_pixel(x, editor.sample(x))[1];
            assert!((py - expected).abs() < 0.05, "at {x}: {py} and {expected}");
        }
    }

    let whole = self::editor(vec![point(0.0, 0.0), point(3.33, 0.7), point(10.0, -0.25)]);
    let key = whole.view().to_pixel(3.33, 0.7);
    assert!(
        line(&whole.line_path())
            .iter()
            .any(|at| (at[0] - key[0]).abs() < 0.01 && (at[1] - key[1]).abs() < 0.01),
        "a key between two columns is still on the line"
    );
}

#[test]
fn an_outside_change_ends_the_gesture_it_replaced() {
    let mut editor = editor(three());
    editor.select(Some(2)).unwrap();
    editor.press_point(2, [100.0, 50.0]);
    editor.drag_to([90.0, 50.0]);

    let shorter = vec![point(0.0, 0.0), point(1.0, 1.0)];
    editor.set_points(shorter.clone()).unwrap();
    assert!(!editor.is_dragging());
    assert_eq!(editor.points(), shorter);
    assert_eq!(editor.selected(), None, "the selected point is gone");
    assert_eq!(editor.release(), None);
    assert!(editor.set_points(vec![point(0.0, 0.0)]).is_err());
    assert_eq!(editor.points(), shorter, "a refused curve changes nothing");
}

#[test]
fn the_readout_spells_the_selected_point_in_the_domains_units() {
    let mut editor = editor(three());
    assert_eq!(editor.readout(), "");
    editor.select(Some(1)).unwrap();
    assert_eq!(editor.readout(), "5.000 s, 0.500 gain");
    assert!(editor.select(Some(3)).is_err());
}

mod binding {
    use super::super::action_reads::Stream;
    use super::super::presentation_writes::{Host, answer};
    use super::super::windows_edges::{Retained, retired_gui};
    use super::*;
    use crate::native::{HostRequest, PresentationOperation};
    use crate::{EditorGui, EditorPluginSession, EditorWindow, bind_curve, editor_window, json};
    use std::cell::Cell;

    thread_local! {
        static VISIBLE: Cell<Option<([f64; 2], [f64; 2])>> = const { Cell::new(None) };
    }

    struct BoundCurveWindow {
        curve: CurveEditor<Envelope>,
    }

    impl Default for BoundCurveWindow {
        fn default() -> Self {
            Self { curve: editor(three()) }
        }
    }

    #[editor_window(id = "test.curve.bound")]
    impl EditorWindow for BoundCurveWindow {
        fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            bind_curve(gui, &surface(6), |window| &mut window.curve, |_, _, _| Ok(()))?;
            gui.on_action("probe-visible", |window, _, _| {
                VISIBLE.set(Some(window.curve.view().visible()));
                Ok(())
            })?;
            Ok(())
        }
    }

    fn no_curve(_: &mut Retained) -> &mut CurveEditor<Envelope> {
        unreachable!("retired GUI rejects before accessing window curve")
    }

    #[test]
    fn bind_curve_wires_actions_and_rejects_retired_gui() {
        let sent = Cell::new(false);
        let session = EditorPluginSession::with_transport(move |request| match request {
            HostRequest::ClaimToken => Ok(json!(1)),
            HostRequest::Presentation {
                operation: PresentationOperation::ReadActions { cursor },
                ..
            } => {
                let bytes = if sent.replace(true) {
                    Stream::holding(2, 2, &[]).read(cursor)
                } else {
                    Stream::holding(0, 2, &[(0, "env-zoom-in"), (1, "probe-visible")]).read(cursor)
                };
                Ok(json!(bytes))
            }
            HostRequest::Presentation {
                operation: PresentationOperation::Execute { message },
                ..
            } => Ok(json!(answer(Host::Takes, &message))),
            _ => Err("unexpected host call".into()),
        });
        session.call("windowOpen", &json!("test.curve.bound")).unwrap();
        session.call("windowPresent", &json!({"test.curve.bound": 1})).unwrap();
        assert_eq!(VISIBLE.take(), Some(([2.5, 7.5], [-0.5, 0.5])));
        session.shutdown();

        let (retired_session, retired) = retired_gui();
        assert!(bind_curve(&retired, &surface(6), no_curve, |_, _, _| Ok(())).is_err());
        retired_session.shutdown();
    }

    #[derive(Default)]
    struct RemountCurveWindow {
        curve: Option<CurveEditor<Envelope>>,
    }

    #[editor_window(id = "test.curve.remount")]
    impl EditorWindow for RemountCurveWindow {
        fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            self.curve = Some(editor(three()));
            gui.on_action("present-curve", |window, gui, _| {
                let ui = gui.presentation()?.unwrap();
                window.curve.as_mut().unwrap().present(&ui)?;
                Ok(())
            })?;
            Ok(())
        }
    }

    #[test]
    fn remounting_curve_editor_to_a_new_document_rebinds_element_pool() {
        use crate::ui::{
            UiCommandResult, UiCommandResultValue, UiCommandResultValueData, UiDirectResult, UiElementId,
            UiMessageRootKind, UiMessageWriter,
        };
        use std::rc::Rc;

        let doc = Rc::new(Cell::new(1_u64));
        let doc_ref = Rc::clone(&doc);
        let finds = Rc::new(Cell::new(0_usize));
        let finds_ref = Rc::clone(&finds);
        let batch_n = Rc::new(Cell::new(0_u64));
        let batch_ref = Rc::clone(&batch_n);

        let session = EditorPluginSession::with_transport(move |request| match request {
            HostRequest::ClaimToken => Ok(json!(1)),
            HostRequest::Presentation {
                operation: PresentationOperation::ReadActions { cursor },
                ..
            } => {
                let n = batch_ref.get();
                batch_ref.set(n + 1);
                let bytes = if cursor <= n {
                    Stream::holding(0, n + 1, &[(n, "present-curve")]).read(cursor)
                } else {
                    Stream::holding(0, n, &[]).read(cursor)
                };
                Ok(json!(bytes))
            }
            HostRequest::Presentation {
                operation: PresentationOperation::Execute { message },
                ..
            } => {
                let parsed = crate::ui::UiMessage::parse(&message).unwrap();
                let commands = parsed.presentation_commands().unwrap();
                let id = commands[0].command().unwrap();
                let res = match commands[0].data().unwrap() {
                    crate::ui::UiPresentationCommandData::TryGetDocumentInstance(_) => UiCommandResult::served(
                        id,
                        UiCommandResultValue::new(UiCommandResultValueData::DocumentInstance(
                            crate::ui::UiDocumentInstanceId::new(doc_ref.get()),
                        )),
                    ),
                    crate::ui::UiPresentationCommandData::TryFindElement(_) => {
                        finds_ref.set(finds_ref.get() + 1);
                        UiCommandResult::served(
                            id,
                            UiCommandResultValue::new(UiCommandResultValueData::Element(UiElementId::new(
                                finds_ref.get() as u64,
                                1,
                            ))),
                        )
                    }
                    _ => UiCommandResult::served(id, UiCommandResultValue::none()),
                };
                let mut writer = UiMessageWriter::new(UiMessageRootKind::DirectResult);
                let results = writer.push_list(&[res]).unwrap();
                Ok(json!(writer.finish(&UiDirectResult { results }).unwrap()))
            }
            _ => Err("unexpected host call".into()),
        });

        session.call("windowOpen", &json!("test.curve.remount")).unwrap();
        session
            .call("windowPresent", &json!({"test.curve.remount": 1}))
            .unwrap();
        let initial_finds = finds.get();
        assert!(initial_finds > 0);

        session
            .call("windowPresent", &json!({"test.curve.remount": 2}))
            .unwrap();
        assert_eq!(finds.get(), initial_finds);

        doc.set(2);
        session
            .call("windowPresent", &json!({"test.curve.remount": 3}))
            .unwrap();
        assert_eq!(finds.get(), initial_finds * 2);
        session.shutdown();
    }

    #[test]
    fn line_path_stays_inside_panned_view_and_idle_cancel_command_does_not_write() {
        use std::rc::Rc;

        let mut panned = editor(three());
        panned.zoom(2.0).unwrap();
        panned.pan([-20.0, 0.0]);
        let ([low, high], _) = panned.view().visible();
        assert!(low > 0.0 && high > low);
        let drawn = line(&panned.line_path());
        assert!(!drawn.is_empty());
        assert!(
            drawn.iter().all(|[px, _]| *px >= -0.05 && *px <= 100.05),
            "panned points left canvas: {drawn:?}"
        );

        let executes = Rc::new(Cell::new(0_usize));
        let exec_ref = Rc::clone(&executes);
        let sent = Rc::new(Cell::new(false));
        let sent_ref = Rc::clone(&sent);
        let session = EditorPluginSession::with_transport(move |request| match request {
            HostRequest::ClaimToken => Ok(json!(1)),
            HostRequest::Presentation {
                operation: PresentationOperation::ReadActions { cursor },
                ..
            } => {
                let bytes = if sent_ref.replace(true) {
                    super::super::action_reads::command_batch(1, 1, &[])
                } else {
                    super::super::action_reads::command_batch(cursor, 1, &[(0, "env-cancel")])
                };
                Ok(json!(bytes))
            }
            HostRequest::Presentation {
                operation: PresentationOperation::Execute { .. },
                ..
            } => {
                exec_ref.set(exec_ref.get() + 1);
                Ok(json!(answer(Host::Takes, &[])))
            }
            _ => Err("unexpected host call".into()),
        });
        session.call("windowOpen", &json!("test.curve.bound")).unwrap();
        session.call("windowPresent", &json!({"test.curve.bound": 1})).unwrap();
        assert_eq!(executes.get(), 0);
        session.shutdown();
    }
}
