use acacia_tween::{TweenBindings, TweenClip, TweenPlugin, TweenSequence};
use std::sync::{Arc, Mutex};

#[test]
fn retained_prefixes_and_builder_snapshots_keep_authored_order() {
    let mut clip = TweenClip::sequence();
    let mut builder = TweenSequence::create();
    let mut prefixes = Vec::new();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut bindings = TweenBindings::new();
    for index in 0..129 {
        let name = format!("marker{index}");
        let child = TweenClip::callback(name.clone()).unwrap();
        let at = f64::from(index % 2);
        clip = clip.insert(at, child.clone()).unwrap();
        builder.insert(at, child).unwrap();
        let calls = calls.clone();
        acacia_tween::engine::bindings_bind_callback(&mut bindings, name, move |_| calls.lock().unwrap().push(index))
            .unwrap();
        if [30, 31, 32, 63, 64].contains(&index) {
            prefixes.push((clip.clone(), acacia_tween::engine::clip_serialize(&clip).unwrap()));
            let snapshot = builder.to_clip().unwrap();
            prefixes.push((
                snapshot.clone(),
                acacia_tween::engine::clip_serialize(&snapshot).unwrap(),
            ));
        }
    }
    for (prefix, bytes) in prefixes {
        assert_eq!(acacia_tween::engine::clip_serialize(&prefix).unwrap(), bytes);
    }
    let encoded = acacia_tween::engine::clip_serialize(&clip).unwrap();
    assert_eq!(
        acacia_tween::engine::clip_serialize(&builder.to_clip().unwrap()).unwrap(),
        encoded
    );
    let decoded = acacia_tween::engine::clip_deserialize(&encoded).unwrap();
    assert_eq!(acacia_tween::engine::clip_serialize(&decoded).unwrap(), encoded);
    let mut world = acacia_ecs::World::new();
    for clip in [clip, decoded, builder.to_clip().unwrap()] {
        calls.lock().unwrap().clear();
        acacia_tween::engine::handle_complete(
            &acacia_tween::engine::clip_play_with(&clip, &mut world, &bindings).unwrap(),
            &mut world,
        )
        .unwrap();
        assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
        let expected: Vec<_> = (0..129).step_by(2).chain((1..129).step_by(2)).collect();
        assert_eq!(*calls.lock().unwrap(), expected);
    }
}

#[test]
fn dropping_a_large_generated_prefix_does_not_recurse_through_every_placement() {
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            let mut clip = TweenClip::sequence();
            let child = TweenClip::delay(1.).unwrap();
            for _ in 0..65_535 {
                clip = clip.append(child.clone()).unwrap();
            }
            drop(clip);
        })
        .unwrap()
        .join()
        .unwrap();
}
