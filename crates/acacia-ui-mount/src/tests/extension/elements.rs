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
    let mut store = UIDocumentStore::new();
    store.insert(canvas, MountedUIInstance::new(document, None));
    let instance = store.get(canvas).expect("the canvas was just inserted");
    let rows = (0..instance.node_count() as u32)
        .filter(|node| instance.dom().nodes[*node as usize].tag == FIXTURE_TAG)
        .map(|node| UIExtensionElement {
            canvas,
            element: instance.identify(node),
            node,
        })
        .collect();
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
    fn elements(&mut self) -> UIExtensionElements<'_> {
        UIExtensionElements {
            store: &mut self.store,
            sources: &mut self.sources,
            rows: &self.rows,
            owned_values: FIXTURE_VALUES,
        }
    }

    /// Reload the document, the way a canvas does: the slot range is kept and
    /// the generation moves on, so every handle from before is stale.
    fn remount(&mut self) {
        let mut instance = MountedUIInstance::new(built(&[FIXTURE_TAG]), None);
        if let Some(previous) = self.store.get(self.canvas) {
            instance.adopt_identity_of(previous);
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
    let mut elements = lent.elements();

    assert_eq!(elements.value(element, "src"), Ok(None));
    assert_eq!(elements.set_value(element, "src", "clip.mp4"), Ok(true));
    assert_eq!(
        elements.set_value(element, "src", "clip.mp4"),
        Ok(false),
        "writing what is already there changes nothing"
    );
    assert_eq!(elements.value(element, "src"), Ok(Some("clip.mp4")));

    let instance = lent.store.get(lent.canvas).expect("mounted");
    assert_eq!(
        instance.dom().nodes[element.node as usize].attribute("src"),
        None,
        "the authored document still says what the author wrote"
    );
}

#[test]
fn a_value_the_package_did_not_publish_is_refused() {
    let mut lent = lent(&[FIXTURE_TAG]);
    let element = lent.rows[0];
    let mut elements = lent.elements();

    assert_eq!(
        elements.set_value(element, "class", "active"),
        Err(UIExtensionRefusal::NotOwned {
            name: "class".to_owned()
        })
    );
    assert_eq!(elements.value(element, "class"), Ok(None));
}

#[test]
fn a_handle_from_before_a_reload_names_nothing() {
    let mut lent = lent(&[FIXTURE_TAG]);
    let element = lent.rows[0];
    lent.remount();
    let mut elements = lent.elements();

    assert_eq!(
        elements.value(element, "src"),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::Stale))
    );
    assert_eq!(
        elements.set_value(element, "src", "clip.mp4"),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::Stale))
    );
    assert_eq!(
        elements.attach_dynamic_image(element, UIDynamicSourceFormat::Rgba8),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::Stale))
    );
    assert!(
        lent.sources.is_empty(),
        "a refused attach registers nothing"
    );
}

#[test]
fn a_handle_from_another_canvas_is_refused() {
    let mut mine = lent(&[FIXTURE_TAG]);
    // A handle another mount issued: slots are allocated per mount, so it
    // falls outside this canvas's range.
    let theirs = MountedUIInstance::new(built(&[FIXTURE_TAG]), None);
    let foreign = UIExtensionElement {
        canvas: mine.canvas,
        element: theirs.identify(2),
        node: 2,
    };
    let unmounted = UIExtensionElement {
        canvas: mine.world.spawn(),
        element: mine.rows[0].element,
        node: 2,
    };
    let elements = mine.elements();

    assert_eq!(
        elements.value(foreign, "src"),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::ForeignInstance))
    );
    assert_eq!(
        elements.value(unmounted, "src"),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::ForeignInstance)),
        "a canvas this store never mounted is refused before the handle is read"
    );
}

#[test]
fn text_goes_to_the_slot_the_document_holds() {
    let mut lent = lent_document(surface_with(&["#authored"]));
    let element = lent.rows[0];
    let mut elements = lent.elements();

    assert_eq!(elements.read_text(element), Ok(Some("authored".to_owned())));
    assert_eq!(elements.set_text(element, "written"), Ok(true));
    assert_eq!(elements.set_text(element, "written"), Ok(false));
    assert_eq!(elements.read_text(element), Ok(Some("written".to_owned())));
}

#[test]
fn an_element_with_element_children_holds_no_writable_text() {
    let mut lent = lent_document(surface_with(&["span"]));
    let element = lent.rows[0];
    let mut elements = lent.elements();

    assert_eq!(
        elements.set_text(element, "written"),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::NotWritableText))
    );
}

#[test]
fn one_element_presents_one_source() {
    let mut lent = lent(&[FIXTURE_TAG]);
    let element = lent.rows[0];
    let window = lent.window();
    let mut elements = lent.elements();

    let id = elements
        .attach_dynamic_image(element, UIDynamicSourceFormat::Rgba8)
        .expect("the element had none");
    assert_eq!(id, UIDynamicSourceId::new(window, element.element));
    assert_eq!(elements.dynamic_image(element), Ok(Some(id)));
    assert_eq!(
        elements.attach_dynamic_image(element, UIDynamicSourceFormat::Rgba8),
        Err(UIExtensionRefusal::AlreadyAttached)
    );

    assert_eq!(elements.detach_dynamic_image(element), Ok(true));
    assert_eq!(
        elements.detach_dynamic_image(element),
        Ok(false),
        "detaching what was never attached reports nothing removed"
    );
    assert_eq!(elements.dynamic_image(element), Ok(None));
    assert!(lent.sources.is_empty());
}

#[test]
fn two_elements_of_one_canvas_present_different_sources() {
    let mut lent = lent(&[FIXTURE_TAG, FIXTURE_TAG]);
    let (first, second) = (lent.rows[0], lent.rows[1]);
    let mut elements = lent.elements();

    let one = elements
        .attach_dynamic_image(first, UIDynamicSourceFormat::Rgba8)
        .expect("attached");
    let two = elements
        .attach_dynamic_image(second, UIDynamicSourceFormat::Rgba8)
        .expect("attached");

    assert_ne!(one, two);
    assert_eq!(lent.sources.len(), 2);
    assert_eq!(lent.sources.format(one), Some(UIDynamicSourceFormat::Rgba8));
}

#[test]
fn the_rows_a_package_is_given_are_its_own_elements() {
    let mut lent = lent(&[FIXTURE_TAG, "div", FIXTURE_TAG]);
    let elements = lent.elements();

    assert_eq!(elements.len(), 2);
    assert!(!elements.is_empty());
    assert_eq!(
        elements.iter().map(|row| row.node).collect::<Vec<_>>(),
        vec![2, 4]
    );
    assert_eq!(elements.get(1).map(|row| row.node), Some(4));
    assert_eq!(elements.get(2), None);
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
        .style(element.node)
        .background_image
        .clone();
    let mut elements = lent.elements();
    let source = elements
        .attach_dynamic_image(element, UIDynamicSourceFormat::Yuv420Planar)
        .unwrap();
    elements
        .set_image_placement(element, Some(UIImagePlacement::Authored))
        .unwrap();
    assert_eq!(
        elements.set_catalog_image(element, Some("posters/it's (ready).png")),
        Ok(true)
    );
    assert_eq!(elements.dynamic_image(element), Ok(None));
    assert!(!lent.sources.contains(source));
    let instance = lent.store.get(lent.canvas).unwrap();
    assert_eq!(
        instance.view().image_source(element.node),
        Some(&UIImageSource::Asset("posters/it's (ready).png".into()))
    );
    assert_eq!(instance.view().image_placement(element.node), None);
    assert_eq!(instance.style(element.node).background_image, background);
    assert_eq!(lent.elements().set_catalog_image(element, None), Ok(true));
    assert!(lent
        .store
        .get(lent.canvas)
        .unwrap()
        .view()
        .image_source(element.node)
        .is_none());
    lent.remount();
    assert_eq!(
        lent.elements()
            .set_catalog_image(element, Some("stale.png")),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::Stale))
    );
    assert_eq!(
        lent.elements()
            .set_image_placement(element, Some(UIImagePlacement::Authored)),
        Err(UIExtensionRefusal::Handle(UIHandleRefusal::Stale))
    );
}
