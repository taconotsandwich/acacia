use super::*;

/// Edit > Rename opens the row's inline field with the caret at the start
/// and nothing selected, so typing inserts before the old name.
#[test]
fn edit_rename_opens_the_inline_field_with_the_caret_at_the_start() {
    let (mut app, thread, entity) = fixture();
    let ids = nodes(&thread, 1);
    let a = ids[0].clone();
    let selection = a.clone();
    thread
        .handle()
        .command(move |session| session.select_node(&selection))
        .unwrap();
    run_until_idle(&mut app);
    let old = name(&thread, &a);
    menus::open(&mut app, entity, "menu-edit");
    let rename = menus::point(&app, entity, "menu-edit", Some("rename"));
    click_at(&mut app, rename);
    let input = item(&app, entity, &a, "hierarchy-rename-input");
    assert_eq!(focused(&app), Some(input));
    {
        let store = app.world.resource::<UIDocumentStore>();
        let selection = store.get(entity).unwrap().selection(&app.world);
        assert_eq!((selection.anchor(), selection.caret()), (0, 0));
    }
    type_text(&mut app, "Cam2");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(name(&thread, &a), format!("Cam2{old}"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's inline rename is a `FlatField` (`world_hierarchy.slint` 343-366):
/// Escape keeps the old name (`flat_field.slint` 115-125) and Enter renames,
/// and either takes the field down with the keyboard focus on it, so Edit >
/// Rename opens it again.
#[test]
fn escape_or_enter_in_an_inline_rename_takes_it_down_and_drops_focus() {
    let (mut app, thread, entity) = fixture();
    let ids = nodes(&thread, 1);
    let a = ids[0].clone();
    let selection = a.clone();
    thread
        .handle()
        .command(move |session| session.select_node(&selection))
        .unwrap();
    run_until_idle(&mut app);
    let old = name(&thread, &a);
    let open = |app: &mut App| {
        menus::open(app, entity, "menu-edit");
        let rename = menus::point(app, entity, "menu-edit", Some("rename"));
        click_at(app, rename);
        let input = item(app, entity, &a, "hierarchy-rename-input");
        assert_eq!(focused(app), Some(input));
        input
    };
    for (key, renamed) in [("Escape", old.clone()), ("Enter", format!("abc{old}"))] {
        let input = open(&mut app);
        assert_eq!(text(&app, entity, input), old, "{key}");
        type_text(&mut app, "abc");
        viewport::keys(&mut app, &[(key, true), (key, false)]);
        assert_eq!(name(&thread, &a), renamed, "{key}");
        assert!(!visible(&app, entity, input), "{key}");
        assert_eq!(focused(&app), None, "{key}");
        assert_eq!(selected(&thread), vec![a.clone()], "{key}");
    }
    let input = open(&mut app);
    assert_eq!(text(&app, entity, input), format!("abc{old}"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
