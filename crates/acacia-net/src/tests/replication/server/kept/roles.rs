use super::*;

/// Each edit changes the nodes that only one role has: `limited` and those
/// below it.
#[test]
fn a_node_has_the_role_of_the_node_it_is_below_now() {
    let mut scene = Scene::new();
    let [root, limited, child, below, other] = [(); 5].map(|()| scene.spawn(SCRIPTS));
    for node in [root, limited, child, below, other] {
        scene.join(node, root);
    }
    scene.world.set_parent(below, child);
    let mut expect = |edit: &str, named: [bool; 4], change: &dyn Fn(&mut Scene)| {
        change(&mut scene);
        let sent = scene.emit(&BOTH).unwrap();
        assert!(!sent.is_empty(), "{edit}");
        assert_eq!(
            [limited, child, below, other].map(|node| scene.id(node).is_some()),
            named,
            "{edit}"
        );
        assert!(scene.id(root).is_some());
        scene.assert_sent();
        assert!(scene.emit(&BOTH).unwrap().is_empty(), "{edit}");
        let work = scene.server.last_emit_work;
        assert_eq!((work.script_changes, work.managed_scripts_compared), (0, 0), "{edit}");
        assert_eq!(work.node_roles_walked, 0, "{edit}");
    };
    expect("no role", [true; 4], &|_| {});
    expect("a role is added", [false, true, true, true], &|scene| {
        scene.limit(limited, Some("server"));
    });
    expect("a subtree moves in", [false, false, false, true], &|scene| {
        scene.world.set_parent(child, limited);
    });
    expect("a node moves out", [false, false, true, true], &|scene| {
        scene.world.set_parent(below, other);
    });
    expect("a node moves in below another", [false, false, true, false], &|scene| {
        scene.world.remove_parent(below);
        scene.world.set_parent(other, child);
    });
    expect("a node loses its parent", [false, false, true, true], &|scene| {
        scene.world.remove_parent(other);
    });
    expect("the role is written to both", [true; 4], &|scene| {
        scene.limit(limited, Some("any"));
    });
    expect("the role is written to one", [false, false, true, true], &|scene| {
        scene.limit(limited, Some("client"));
    });
    expect("a node without a parent gets one", [false; 4], &|scene| {
        scene.world.set_parent(below, child);
        scene.world.set_parent(other, below);
    });
    expect("the role is removed", [true; 4], &|scene| scene.limit(limited, None));
    expect("the role is on the subtree", [true, false, false, false], &|scene| {
        scene.limit(child, Some("server"));
    });
    expect("the node above has it too", [false; 4], &|scene| {
        scene.limit(limited, Some("server"));
        scene.limit(child, None);
    });
    expect("the node with the role is gone", [false, true, true, true], &|scene| {
        scene.despawn(limited);
    });
}

/// A node that lost its parent as another one got one leaves as many nodes
/// with a parent as before.
#[test]
fn a_node_that_loses_its_parent_as_another_gets_one_has_no_role_any_more() {
    let mut scene = Scene::new();
    let [limited, child, other, late] = [(); 4].map(|()| scene.spawn(&[Script::Managed(HEALTH)]));
    scene.limit(limited, Some("server"));
    scene.world.set_parent(child, limited);
    scene.emit(&BOTH).unwrap();
    assert_eq!(
        [limited, child, other].map(|node| scene.id(node).is_some()),
        [false, false, true]
    );

    scene.world.remove_parent(child);
    scene.world.set_parent(late, other);
    scene.emit(&BOTH).unwrap();
    assert_eq!(
        [limited, child, late].map(|node| scene.id(node).is_some()),
        [false, true, true]
    );
    scene.assert_sent();

    scene.world.set_parent(child, limited);
    scene.despawn(late);
    scene.emit(&BOTH).unwrap();
    assert_eq!([child, other].map(|node| scene.id(node).is_some()), [false, true]);
    scene.assert_sent();
}

/// The nodes with a role stay out of it when another node gets a parent.
#[test]
fn a_role_is_looked_up_only_for_a_node_that_moved() {
    let mut scene = Scene::new();
    let [limited, other, plain, late] = [(); 4].map(|()| scene.spawn(&[Script::Managed(HEALTH)]));
    for _ in 0..8 {
        let node = scene.spawn(&[Script::Managed(HEALTH)]);
        scene.world.set_parent(node, limited);
    }
    let mut walked = |change: &dyn Fn(&mut Scene)| {
        change(&mut scene);
        scene.emit(&BOTH).unwrap();
        scene.server.last_emit_work.node_roles_walked
    };
    assert_eq!(walked(&|_| {}), 0);
    assert_eq!(walked(&|scene| scene.world.set_parent(plain, other)), 0);
    assert_eq!(walked(&|scene| scene.limit(limited, Some("server"))), 9);
    assert_eq!(walked(&|_| {}), 0);
    assert_eq!(walked(&|scene| scene.world.set_parent(other, late)), 1);
    assert_eq!(walked(&|_| {}), 0);
}

#[test]
fn a_script_comes_and_goes_unseen_on_a_node_of_one_role() {
    for script in SCRIPTS {
        let mut scene = Scene::new();
        let [root, limited] = [(); 2].map(|()| scene.spawn(&[Script::Managed(HEALTH)]));
        for node in [root, limited] {
            scene.join(node, root);
        }
        scene.limit(limited, Some("server"));
        scene.emit(&BOTH).unwrap();
        for _ in 0..2 {
            scene.reattach(limited, *script, 7);
            assert!(scene.emit(&BOTH).unwrap().is_empty(), "{script:?}");
        }
        scene.limit(limited, None);
        scene.emit(&BOTH).unwrap();
        let key = scene.key(limited, *script);
        assert_eq!(scene.clients[&FIRST][&key].1, 7u32.to_le_bytes());

        scene.limit(limited, Some("server"));
        scene.reattach(limited, *script, 8);
        scene.emit(&BOTH).unwrap();
        assert_eq!(scene.id(limited), None);
        scene.assert_sent();

        scene.detach(limited, *script);
        assert!(scene.emit(&BOTH).unwrap().is_empty(), "{script:?}");
        scene.limit(limited, None);
        scene.emit(&BOTH).unwrap();
        assert!(!scene.clients[&FIRST].contains_key(&scene.key(limited, *script)));
        scene.assert_sent();
    }
}
