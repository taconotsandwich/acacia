use super::*;
use acacia_tween::{TweenBindings, TweenClock, TweenPlugin, TweenSettings, TweenTarget};

fn scalar(name: &str, to: f32, duration: f64) -> TweenClip {
    TweenClip::to(
        TweenTarget::named(name).unwrap(),
        to,
        duration,
        TweenSettings::default(),
    )
    .unwrap()
}

fn document(clip: &TweenClip) -> TweenDocument {
    TweenDocument::read(&clip.serialize().unwrap()).unwrap()
}

#[test]
fn edits_nested_graphs_without_losing_settings_curves_effects_or_join_cursor() {
    let effect = acacia_tween::TweenEffects::punch(
        TweenTarget::<f32>::named("amplitude").unwrap(),
        2.,
        0.5,
        acacia_tween::TweenPunchSettings {
            frequency: 2.,
            damping: 3.,
        },
    )
    .unwrap()
    .with(TweenSettings {
        ease: acacia_tween::TweenEase::curve(
            acacia_tween::TweenCurve::create(
                &[
                    acacia_tween::TweenCurveKey {
                        time: 0.,
                        value: 0.,
                        in_tangent: 0.,
                        out_tangent: 0.,
                    },
                    acacia_tween::TweenCurveKey {
                        time: 1.,
                        value: 1.,
                        in_tangent: 2.,
                        out_tangent: 2.,
                    },
                ],
                acacia_tween::TweenCurveInterpolation::CubicHermite,
            )
            .unwrap(),
        ),
        repeat: acacia_tween::TweenRepeat::yoyo(2).unwrap(),
        ..Default::default()
    })
    .unwrap();
    let clip = TweenClip::sequence()
        .append(scalar("x", 10., 1.))
        .unwrap()
        .append(effect)
        .unwrap()
        .join(TweenClip::named_callback("finished").unwrap())
        .unwrap();
    let mut doc = document(&clip);
    let settings = doc.nodes()[2]["settings"].clone();
    let effect = doc.nodes()[2]["effect"].clone();
    doc.insert(
        0,
        2.,
        &TweenClip::sequence()
            .append(TweenClip::delay(0.5).unwrap())
            .unwrap(),
    )
    .unwrap();
    doc.move_to(1, 4, 0.25).unwrap();
    let bytes = doc.encode().unwrap();
    let moved = TweenDocument::read(&bytes).unwrap();
    assert_eq!(moved.nodes()[0]["join_at"], 1.);
    assert_eq!(moved.nodes()[1]["settings"], settings);
    assert_eq!(moved.nodes()[1]["effect"], effect);
    assert_eq!(moved.clip().unwrap().duration(), 3.25);
    assert_eq!(moved.nodes()[2]["callback_name"], "finished");
    assert_eq!(moved.nodes()[4]["target"]["name"], "x");
}

#[test]
fn removing_a_group_preserves_later_siblings_and_their_parent_indices() {
    let group = scalar("x", 1., 1.).append(scalar("x", 2., 1.)).unwrap();
    let mut doc = document(
        &TweenClip::sequence()
            .append(group)
            .unwrap()
            .append(scalar("y", 3., 1.))
            .unwrap(),
    );
    doc.remove(1).unwrap();
    assert_eq!(doc.nodes().len(), 2);
    assert_eq!(doc.nodes()[1]["target"]["name"], "y");
    assert_eq!(doc.nodes()[1]["parent"], 0);
    assert_eq!(doc.clip().unwrap().duration(), 3.);
    assert!(doc.remove(0).is_err());
}

#[test]
fn invalid_cycles_concrete_targets_values_and_depth_are_rejected_by_runtime_validation() {
    let nested = TweenClip::sequence().append(TweenClip::sequence()).unwrap();
    let mut doc = document(&nested);
    assert!(doc.move_to(1, 1, 0.).is_err());
    assert!(doc.move_to(0, 1, 0.).is_err());
    assert!(
        doc.insert(1, f64::NAN, &TweenClip::delay(1.).unwrap())
            .is_err()
    );
    let target = TweenTarget::output(0f32, |_, _| {}).unwrap();
    assert!(
        doc.insert(
            1,
            0.,
            &TweenClip::to(target, 1., 1., Default::default()).unwrap()
        )
        .is_err()
    );
    doc.insert(1, 0., &scalar("x", 1., 1.)).unwrap();
    assert!(doc.set_field(2, "/parent", 2.into()).is_err());
    doc.set_field(2, "/duration", (-1).into()).unwrap();
    assert!(doc.encode().is_err());
    let mut clip = TweenClip::delay(1.).unwrap();
    for _ in 0..65 {
        clip = TweenClip::sequence().append(clip).unwrap();
    }
    assert!(doc.insert(1, 0., &clip).is_err());
}

#[test]
fn edited_capture_graph_plays_through_the_native_evaluator() {
    let clip = scalar("x", 10., 1.)
        .append(TweenClip::delay(0.5).unwrap())
        .unwrap()
        .append(scalar("x", 20., 1.))
        .unwrap();
    let mut doc = document(&clip);
    doc.set_field(0, "/settings/clock", (TweenClock::Manual as u8).into())
        .unwrap();
    doc.set_field(3, "/to/0", 30.into()).unwrap();
    let mut world = acacia_ecs::World::new();
    let values = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let capture = values.clone();
    let output = TweenTarget::output(0f32, move |_, v| capture.lock().unwrap().push(v)).unwrap();
    let mut bindings = TweenBindings::new();
    bindings.bind_target("x", output).unwrap();
    let handle = doc
        .clip()
        .unwrap()
        .play_with(&mut world, &bindings)
        .unwrap();
    TweenPlugin::advance_manual(&mut world, 2.).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(*values.lock().unwrap(), [20.]);
    assert!(handle.is_active(&world));
    TweenPlugin::advance_manual(&mut world, 0.5).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(*values.lock().unwrap(), [20., 30.]);
    assert!(!handle.is_active(&world));
}

#[test]
fn asset_edits_import_and_undo_exact_bytes_without_saving_invalid_or_noop_changes() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let mut state = EditorState::default();
    std::fs::create_dir_all(project_dir.join("assets")).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-tweening\"]\n",
    )
    .unwrap();
    state.set_project("Tween", project_dir.to_string_lossy(), "Ready");
    let service = super::super::project_import_service_for_project(&project_dir).unwrap();
    let path = create_tween_asset(&service, &mut state, "Move").unwrap();
    let asset = state
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == path)
        .unwrap();
    let file = project_dir.join(path);
    let before = std::fs::read(&file).unwrap();
    assert_eq!(TweenClip::deserialize(&before).unwrap().duration(), 0.);
    let clip = scalar("x", 10., 1.).append(scalar("x", 20., 1.)).unwrap();
    let insert = tween_insert_clip(&service, &mut state, &asset.id, 0, 0.5, &clip).unwrap();
    assert!(insert.has_effect());
    assert_ne!(
        insert.before_generation_sha256,
        insert.after_generation_sha256
    );
    let inserted = std::fs::read(&file).unwrap();
    assert_eq!(TweenClip::deserialize(&inserted).unwrap().duration(), 2.5);
    insert.undo(&service).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), before);
    insert.redo(&service).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), inserted);
    let noop =
        tween_set_field(&service, &mut state, &asset.id, 2, "/duration", 1.0.into()).unwrap();
    assert!(!noop.has_effect());
    assert_eq!(std::fs::read(&file).unwrap(), inserted);
    assert!(tween_set_field(&service, &mut state, &asset.id, 2, "/duration", (-1).into()).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), inserted);
    assert!(
        inspector_fields(&project_dir, &asset.path)
            .iter()
            .any(|row| row.editable && row.field_key == "tween:2:/to")
    );
    let edit = super::super::set_project_asset_field_journaled(
        &service,
        &mut state,
        &asset.id,
        "tween:2:/to",
        "15",
    )
    .unwrap();
    assert!(edit.has_effect());
    assert_eq!(
        document(&TweenClip::deserialize(&std::fs::read(&file).unwrap()).unwrap()).nodes()[2]["to"]
            [0],
        15.
    );
    edit.undo(&service).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), inserted);
    assert!(create_tween_asset(&service, &mut state, "Move").is_err());
    assert!(create_tween_asset(&service, &mut state, "../escape").is_err());
}
