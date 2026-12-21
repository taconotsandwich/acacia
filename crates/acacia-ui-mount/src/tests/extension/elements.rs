// What a handle is worth, and what it is refused.
//
// These lend a package the same three things the driver lends it -- the store,
// the dynamic source registry and its own rows -- without running a frame, so
// each refusal is pinned on its own.

/// One `<surface>` holding `children`: `#text` for a run, anything else for an
/// element child.
fn surface_with(children: &[&str]) -> Arc<CompiledUIDocument> {
    let mut dom = DomTree::new();
    let root = dom.root;
    let body = dom.add_node(root, "body");
    let surface = dom.add_node(body, FIXTURE_TAG);
    for child in children {
        match child.strip_prefix('#') {
            Some(text) => dom.add_text(surface, text),
            None => dom.add_node(surface, child),
        };
    }
    Arc::new(crate::test_support::from_dom(dom, Vec::new()))
}

/// What the driver lends a package for one frame.
struct Lent {
    world: World,
    store: UIDocumentStore,
    sources: UIDynamicImageSources,
    rows: Vec<UIExtensionElement>,
    canvas: Entity,
}

fn lent_document(document: Arc<CompiledUIDocument>) -> Lent {
    let mut world = World::new();
    let canvas = world.spawn();
    let instance = MountedUIInstance::mount(&mut world, canvas, document, None);
    let rows = {
        let views = crate::ecs_dom::UIWorldViews::new(&world);
        let tree = views.tree(&instance);
        tree.pre_order()
            .filter(|&node| tree.tag(node) == FIXTURE_TAG)
            .map(|node| UIExtensionElement {
                canvas,
                element: instance.identify(node),
                node,
            })
            .collect()
    };
    let mut store = UIDocumentStore::new();
    store.insert(canvas, instance);
    Lent {
        world,
        store,
        sources: UIDynamicImageSources::new(),
        rows,
        canvas,
    }
}

fn lent(tags: &[&str]) -> Lent {
    lent_document(built(tags))
}

impl Lent {
    fn frame(&mut self) -> UIExtensionFrame<'_> {
        UIExtensionFrame {
            world: &mut self.world,
            elements: UIExtensionElements {
                store: &mut self.store,
                sources: &mut self.sources,
                rows: &self.rows,
                owned_values: FIXTURE_VALUES,
            },
        }
    }

    /// Reload the document, the way a canvas does: the previous ECS subtree is
    /// despawned and the generation moves on, so every handle from before is
    /// stale.
    fn remount(&mut self) {
        let previous = self.store.remove(self.canvas);
        let prev_gen = previous.as_ref().map(MountedUIInstance::generation);
        if let Some(old) = previous {
            old.unmount(&mut self.world);
        }
        let mut instance = MountedUIInstance::mount(&mut self.world, self.canvas, built(&[FIXTURE_TAG]), None);
        if let Some(generation) = prev_gen {
            instance.generation = generation + 1;
        }
        self.store.insert(self.canvas, instance);
    }

    fn window(&self) -> acacia_window::WindowId {
        self.store
            .get(self.canvas)
            .expect("the canvas is mounted")
            .target_window
    }
}

#[test]
fn a_value_is_written_to_the_mount_and_not_to_the_document() {
    let mut lent = lent(&[FIXTURE_TAG]);
    let element = lent.rows[0];
    {
        let mut frame = lent.frame();
        assert_eq!(frame.elements.value(frame.world, element, "src"), Ok(None));
        assert_eq!(
            frame.elements.set_value(frame.world, element, "src", "clip.mp4"),
            Ok(true)
        );
        assert_eq!(
            frame.elements.set_value(frame.world, element, "src", "clip.mp4"),
            Ok(false),
            "writing what is already there changes nothing"
        );
        assert_eq!(
            frame.elements.value(frame.world, element, "src"),
            Ok(Some("clip.mp4".to_owned()))
        );
    }

    let authored_src = lent
        .world
        .get::<crate::components::UIElement>(element.node)
        .and_then(|el| el.authored_attribute("src").map(str::to_owned));
    assert_eq!(
        authored_src, None,
        "the authored document still says what the author wrote"
    );
}

#[test]
fn a_value_the_package_did_not_publish_is_refused() {
    let mut lent = lent(&[FIXTURE_TAG]);
    let element = lent.rows[0];
    let mut frame = lent.frame();

    assert_eq!(
        frame.elements.set_value(frame.world, element, "class", "active"),
        Err(UIExtensionRefusal::NotOwned {
            name: "class".to_owned()
        })
    );
    assert_eq!(frame.elements.value(frame.world, element, "class"), Ok(None));
}

#[test]
fn a_handle_from_before_a_reload_names_nothing() {
    let mut lent = lent(&[FIXTURE_TAG]);
    let element = lent.rows[0];
    lent.remount();
    {
        let mut frame = lent.frame();
        assert_eq!(
            frame.elements.value(frame.world, element, "src"),
            Err(UIExtensionRefusal::Handle(UIHandleRefusal::Stale))
        );
        assert_eq!(
            frame.elements.set_value(frame.world, element, "src", "clip.mp4"),
            Err(UIExtensionRefusal::Handle(UIHandleRefusal::Stale))
        );
        assert_eq!(
            frame
                .elements
                .attach_dynamic_image(frame.world, element, UIDynamicSourceFormat::Rgba8),
            Err(UIExtensionRefusal::Handle(UIHandleRefusal::Stale))
        );
    }
    assert!(lent.sources.is_empty(), "a refused attach registers nothing");
}

#[test]
fn a_handle_from_another_canvas_is_refused() {
    let mut mine = lent(&[FIXTURE_TAG]);
    let other_canvas = mine.world.spawn();
    let theirs = MountedUIInstance::mount(&mut mine.world, other_canvas, built(&[FIXTURE_TAG]), None);
    let their_node = theirs
        .query_selector(&mine.world, FIXTURE_TAG)
        .expect("document has a surface");
    let foreign = UIExtensionElement {
        canvas: mine.canvas,
        element: theirs.identify(their_node),
        node: their_node,
    };
    let unmounted = UIExtensionElement {
        canvas: mine.world.spawn(),
        element: mine.rows[0].element,
        node: mine.rows[0].node,
    };
    let frame = mine.frame();

    assert_eq!(
        frame.elements.value(frame.world, foreign, "src"),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::ForeignInstance))
    );
    assert_eq!(
        frame.elements.value(frame.world, unmounted, "src"),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::ForeignInstance)),
        "a canvas this store never mounted is refused before the handle is read"
    );
}

#[test]
fn text_goes_to_the_slot_the_document_holds() {
    let mut lent = lent_document(surface_with(&["#authored"]));
    let element = lent.rows[0];
    let mut frame = lent.frame();

    assert_eq!(
        frame.elements.read_text(frame.world, element),
        Ok(Some("authored".to_owned()))
    );
    assert_eq!(frame.elements.set_text(frame.world, element, "written"), Ok(true));
    assert_eq!(frame.elements.set_text(frame.world, element, "written"), Ok(false));
    assert_eq!(
        frame.elements.read_text(frame.world, element),
        Ok(Some("written".to_owned()))
    );
}

#[test]
fn an_element_with_element_children_holds_no_writable_text() {
    let mut lent = lent_document(surface_with(&["span"]));
    let element = lent.rows[0];
    let mut frame = lent.frame();

    assert_eq!(
        frame.elements.set_text(frame.world, element, "written"),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::NotWritableText))
    );
}

#[test]
fn one_element_presents_one_source() {
    let mut lent = lent(&[FIXTURE_TAG]);
    let element = lent.rows[0];
    let window = lent.window();
    {
        let mut frame = lent.frame();
        let id = frame
            .elements
            .attach_dynamic_image(frame.world, element, UIDynamicSourceFormat::Rgba8)
            .expect("the element had none");
        assert_eq!(id, UIDynamicSourceId::new(window, element.element));
        assert_eq!(frame.elements.dynamic_image(frame.world, element), Ok(Some(id)));
        assert_eq!(
            frame
                .elements
                .attach_dynamic_image(frame.world, element, UIDynamicSourceFormat::Rgba8),
            Err(UIExtensionRefusal::AlreadyAttached)
        );

        assert_eq!(frame.elements.detach_dynamic_image(frame.world, element), Ok(true));
        assert_eq!(
            frame.elements.detach_dynamic_image(frame.world, element),
            Ok(false),
            "detaching what was never attached reports nothing removed"
        );
        assert_eq!(frame.elements.dynamic_image(frame.world, element), Ok(None));
    }
    assert!(lent.sources.is_empty());
}

#[test]
fn two_elements_of_one_canvas_present_different_sources() {
    let mut lent = lent(&[FIXTURE_TAG, FIXTURE_TAG]);
    let (first, second) = (lent.rows[0], lent.rows[1]);
    let (one, two) = {
        let mut frame = lent.frame();
        let one = frame
            .elements
            .attach_dynamic_image(frame.world, first, UIDynamicSourceFormat::Rgba8)
            .expect("attached");
        let two = frame
            .elements
            .attach_dynamic_image(frame.world, second, UIDynamicSourceFormat::Rgba8)
            .expect("attached");
        (one, two)
    };

    assert_ne!(one, two);
    assert_eq!(lent.sources.len(), 2);
    assert_eq!(lent.sources.format(one), Some(UIDynamicSourceFormat::Rgba8));
}

#[test]
fn the_rows_a_package_is_given_are_its_own_elements() {
    let mut lent = lent(&[FIXTURE_TAG, "div", FIXTURE_TAG]);
    let expected = {
        let instance = lent.store.get(lent.canvas).unwrap();
        let views = crate::ecs_dom::UIWorldViews::new(&lent.world);
        let tree = views.tree(instance);
        let body = tree.query_selector("body").unwrap();
        let children = tree.children(body);
        vec![children[0], children[2]]
    };
    let frame = lent.frame();

    assert_eq!(frame.elements.len(), 2);
    assert!(!frame.elements.is_empty());
    assert_eq!(
        frame.elements.iter().map(|row| row.node).collect::<Vec<_>>(),
        expected
    );
    assert_eq!(frame.elements.get(1).map(|row| row.node), Some(expected[1]));
    assert_eq!(frame.elements.get(2), None);
}

#[test]
fn a_catalog_poster_retires_the_dynamic_source_without_changing_css() {
    use acacia_ui_paint::{UIImagePlacement, UIImageSource};
    let mut lent = lent(&[FIXTURE_TAG]);
    let element = lent.rows[0];
    let background = lent
        .store
        .get(lent.canvas)
        .unwrap()
        .style(&lent.world, element.node)
        .background_image
        .clone();
    let source = {
        let mut frame = lent.frame();
        let source = frame
            .elements
            .attach_dynamic_image(frame.world, element, UIDynamicSourceFormat::Yuv420Planar)
            .unwrap();
        frame
            .elements
            .set_image_placement(frame.world, element, Some(UIImagePlacement::Authored))
            .unwrap();
        assert_eq!(
            frame
                .elements
                .set_catalog_image(frame.world, element, Some("posters/it's (ready).png")),
            Ok(true)
        );
        assert_eq!(frame.elements.dynamic_image(frame.world, element), Ok(None));
        source
    };
    assert!(!lent.sources.contains(source));
    {
        let instance = lent.store.get(lent.canvas).unwrap();
        let views = crate::ecs_dom::UIWorldViews::new(&lent.world);
        let tree = views.tree(instance);
        assert_eq!(
            tree.image_source(element.node),
            Some(&UIImageSource::Asset("posters/it's (ready).png".into()))
        );
        assert_eq!(tree.image_placement(element.node), None);
        assert_eq!(instance.style(&lent.world, element.node).background_image, background);
    }
    {
        let mut frame = lent.frame();
        assert_eq!(frame.elements.set_catalog_image(frame.world, element, None), Ok(true));
    }
    {
        let instance = lent.store.get(lent.canvas).unwrap();
        assert!(
            crate::ecs_dom::UIWorldViews::new(&lent.world)
                .tree(instance)
                .image_source(element.node)
                .is_none()
        );
    }
    lent.remount();
    let mut frame = lent.frame();
    assert_eq!(
        frame
            .elements
            .set_catalog_image(frame.world, element, Some("stale.png")),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::Stale))
    );
    assert_eq!(
        frame
            .elements
            .set_image_placement(frame.world, element, Some(UIImagePlacement::Authored)),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::Stale))
    );
}
