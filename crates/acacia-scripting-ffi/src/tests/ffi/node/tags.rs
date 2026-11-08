fn tag_world() -> World {
    let mut world = setup_node_world();
    world.insert_resource(
        acacia_ecs::TagRegistry::new(["Actor.Enemy.Boss", "Actor.Ally", "Quest.Target", "Ghost"])
            .unwrap(),
    );
    world
}

fn tags_change(node: FfiEntity, names: &[u8], operation: u8) -> StatusCode {
    // SAFETY: `names` is a live slice of `names.len()` readable bytes.
    unsafe { acacia_node_tags_change(node, names.as_ptr(), names.len() as i32, operation) }
}

fn tags_match(node: FfiEntity, query: &[u8], mode: u8, matching: u8) -> i32 {
    // SAFETY: `query` is a live slice of `query.len()` readable bytes.
    unsafe { acacia_node_tags_match(node, query.as_ptr(), query.len() as i32, mode, matching) }
}

fn tags_size_query(node: FfiEntity) -> i32 {
    // SAFETY: a null buffer with capacity 0 only queries the encoded length.
    unsafe { acacia_node_tags_get(node, std::ptr::null_mut(), 0) }
}

#[test]
fn node_tags_validate_before_mutation_and_round_trip_names() {
    let mut world = tag_world();
    let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    enter_world(&mut world, |_| {
        let node = FfiEntity::from(node);
        let names = b"Actor.Enemy.Boss\nQuest.Target";
        assert_eq!(tags_change(node, names, 0), StatusCode::Ok);
        assert_eq!(tags_change(node, b"Actor.Ally\nUnknown", 0), StatusCode::InvalidArgument);
        let size = tags_size_query(node);
        let mut out = vec![0; (-size) as usize];
        // SAFETY: `out` is a live buffer of `out.len()` writable bytes.
        let written = unsafe { acacia_node_tags_get(node, out.as_mut_ptr(), out.len() as i32) };
        assert_eq!(written, -size);
        assert_eq!(out, names);
        assert_eq!(tags_match(node, b"Actor.Enemy", 0, 0), 0);
        assert_eq!(tags_match(node, b"Actor.Enemy", 0, 1), 1);
        assert_eq!(tags_change(node, b"Quest.Target", 2), StatusCode::Ok);
        assert_eq!(tags_match(node, b"Quest.Target", 2, 0), 1);
        assert_eq!(tags_change(node, b"", 0), StatusCode::Ok);
        assert_eq!(tags_size_query(node), 0);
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
        // SAFETY: the literal is 11 readable bytes and `out` holds 1 writable slot.
        let active = unsafe {
            acacia_node_find_tags(b"Actor.Enemy".as_ptr(), 11, 0, 1, 0, out.as_mut_ptr(), 1)
        };
        assert_eq!(active, 1);
        assert_eq!(out[0], a.into());
        // SAFETY: the literal is 11 readable bytes and `out` holds 1 writable slot.
        let any = unsafe {
            acacia_node_find_tags(b"Actor.Enemy".as_ptr(), 11, 0, 1, 1, out.as_mut_ptr(), 1)
        };
        assert_eq!(any, 2);
        // SAFETY: the literal is 11 readable bytes; a null output with capacity 0 only counts.
        let unmatched = unsafe {
            acacia_node_find_tags(b"Actor.Enemy".as_ptr(), 11, 0, 0, 1, std::ptr::null_mut(), 0)
        };
        assert_eq!(unmatched, 0);
        // SAFETY: the literal is 7 readable bytes; a null output with capacity 0 only counts.
        let unknown = unsafe {
            acacia_node_find_tags(b"Unknown".as_ptr(), 7, 0, 0, 1, std::ptr::null_mut(), 0)
        };
        assert_eq!(unknown, -1);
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
        // SAFETY: the spans index `bytes`, the span arrays hold 3 values, `out` holds 3
        // slots (stride 1) and `counts` holds 3 slots.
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
        // SAFETY: as above, with a null output and stride 0 so only `counts` is written.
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
            // SAFETY: the literal is 5 readable bytes, the span arrays hold 1 value, the
            // output is null with stride 0, and `counts` holds 1 slot.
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
        // SAFETY: the export rejects the null output with stride 1 before writing.
        let status = unsafe {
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
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(counts, [42]);
    })
    .expect("no world is bound");
}
