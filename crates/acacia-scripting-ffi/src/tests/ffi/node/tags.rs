fn tag_world() -> World {
    let mut world = setup_node_world();
    world.insert_resource(
        acacia_ecs::TagRegistry::new(["Actor.Enemy.Boss", "Actor.Ally", "Quest.Target", "Ghost"])
            .unwrap(),
    );
    world
}

#[test]
fn node_tags_validate_before_mutation_and_round_trip_names() {
    let mut world = tag_world();
    let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    enter_world(&mut world, |_| {
        let names = b"Actor.Enemy.Boss\nQuest.Target";
        assert_eq!(
            unsafe { acacia_node_tags_change(node.into(), names.as_ptr(), names.len() as i32, 0) },
            StatusCode::Ok
        );
        let invalid = b"Actor.Ally\nUnknown";
        assert_eq!(
            unsafe {
                acacia_node_tags_change(node.into(), invalid.as_ptr(), invalid.len() as i32, 0)
            },
            StatusCode::InvalidArgument
        );
        let size = unsafe { acacia_node_tags_get(node.into(), std::ptr::null_mut(), 0) };
        let mut out = vec![0; (-size) as usize];
        assert_eq!(
            unsafe { acacia_node_tags_get(node.into(), out.as_mut_ptr(), out.len() as i32) },
            -size
        );
        assert_eq!(out, names);
        assert_eq!(
            unsafe { acacia_node_tags_match(node.into(), b"Actor.Enemy".as_ptr(), 11, 0, 0) },
            0
        );
        assert_eq!(
            unsafe { acacia_node_tags_match(node.into(), b"Actor.Enemy".as_ptr(), 11, 0, 1) },
            1
        );
        assert_eq!(
            unsafe { acacia_node_tags_change(node.into(), b"Quest.Target".as_ptr(), 12, 2) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_node_tags_match(node.into(), b"Quest.Target".as_ptr(), 12, 2, 0) },
            1
        );
        assert_eq!(
            unsafe { acacia_node_tags_change(node.into(), b"".as_ptr(), 0, 0) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_node_tags_get(node.into(), std::ptr::null_mut(), 0) },
            0
        );
    })
    .expect("no world is bound");
}

#[test]
fn tag_search_is_explicit_about_activity_and_skips_raw_entities() {
    let mut world = tag_world();
    let raw = world.spawn();
    let a = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let b = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    for entity in [raw, a, b] {
        world.set_tags(entity, ["Actor.Enemy.Boss"]).unwrap();
    }
    world.set_active(b, false);
    enter_world(&mut world, |_| {
        let mut out = [FfiEntity(0); 1];
        assert_eq!(
            unsafe {
                acacia_node_find_tags(b"Actor.Enemy".as_ptr(), 11, 0, 1, 0, out.as_mut_ptr(), 1)
            },
            1
        );
        assert_eq!(out[0], a.into());
        assert_eq!(
            unsafe {
                acacia_node_find_tags(b"Actor.Enemy".as_ptr(), 11, 0, 1, 1, out.as_mut_ptr(), 1)
            },
            2
        );
        assert_eq!(
            unsafe {
                acacia_node_find_tags(
                    b"Actor.Enemy".as_ptr(),
                    11,
                    0,
                    0,
                    1,
                    std::ptr::null_mut(),
                    0,
                )
            },
            0
        );
        assert_eq!(
            unsafe {
                acacia_node_find_tags(b"Unknown".as_ptr(), 7, 0, 0, 1, std::ptr::null_mut(), 0)
            },
            -1
        );
    })
    .expect("no world is bound");
}

#[test]
fn tag_batch_search_counts_duplicates_and_truncation_in_one_scan() {
    let mut world = tag_world();
    let a = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let b = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world
        .set_tags(a, ["Actor.Enemy.Boss", "Quest.Target"])
        .unwrap();
    world.set_tags(b, ["Actor.Enemy.Boss"]).unwrap();
    enter_world(&mut world, |_| {
        let bytes = b"Actor.EnemyQuest.TargetActor.Enemy";
        let mut counts = [0; 3];
        let mut out = [FfiEntity(0); 3];
        let status = unsafe {
            acacia_node_find_tags_batch(
                bytes.as_ptr(),
                bytes.len() as i32,
                [0, 11, 23].as_ptr(),
                [11, 12, 11].as_ptr(),
                0,
                1,
                1,
                out.as_mut_ptr(),
                counts.as_mut_ptr(),
                1,
                3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(counts, [2, 1, 2]);
        assert_eq!(out, [a.into(); 3]);
        let status = unsafe {
            acacia_node_find_tags_batch(
                bytes.as_ptr(),
                bytes.len() as i32,
                [0, 11, 23].as_ptr(),
                [11, 12, 11].as_ptr(),
                0,
                1,
                1,
                std::ptr::null_mut(),
                counts.as_mut_ptr(),
                0,
                3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(counts, [2, 1, 2]);
    })
    .expect("no world is bound");
}

#[test]
fn tag_batch_rejects_bad_spans_without_writing_output() {
    let mut world = tag_world();
    enter_world(&mut world, |_| {
        let mut counts = [42];
        for (offset, length) in [(-1, 1), (0, -1), (0, 99), (99, 1)] {
            let status = unsafe {
                acacia_node_find_tags_batch(
                    b"Ghost".as_ptr(),
                    5,
                    [offset].as_ptr(),
                    [length].as_ptr(),
                    0,
                    0,
                    1,
                    std::ptr::null_mut(),
                    counts.as_mut_ptr(),
                    0,
                    1,
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(counts, [42]);
        }
        assert_eq!(
            unsafe {
                acacia_node_find_tags_batch(
                    b"Ghost".as_ptr(),
                    5,
                    [0].as_ptr(),
                    [5].as_ptr(),
                    0,
                    0,
                    1,
                    std::ptr::null_mut(),
                    counts.as_mut_ptr(),
                    1,
                    1,
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(counts, [42]);
    })
    .expect("no world is bound");
}
