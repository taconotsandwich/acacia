// -----------------------------------------------------------------------
// Authored cursor pictures.
//
// A picture is drawn once it has loaded and only where the window can draw
// one; until then, and wherever it never can be, the window shows the shape
// the author named after it.
// -----------------------------------------------------------------------

/// A canvas with an element that asks for the picture keyed `cursor.png`,
/// pointing at (1, 1) with the hand behind it, one that states nothing, and
/// one that asks for the hand alone.
const PICTURE_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#picture { position: absolute; left: 0; top: 0; width: 80px; height: 80px; cursor: url("cursor.png") 1 1, pointer; }
#plain { position: absolute; left: 100px; top: 0; width: 80px; height: 80px; }
#link { position: absolute; left: 0; top: 100px; width: 80px; height: 80px; cursor: pointer; }
</style></head><body><div id="picture"></div><div id="plain"></div><div id="link"></div></body></html>"#;

/// Two by two straight-alpha pixels: red, green, blue, half-clear white.
const PICTURE_PIXELS: [u8; 16] = [
    255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128,
];

/// The baked texture a picture key loads from: `width` by `height` in
/// `format`, holding `pixels`.
fn atex(width: u32, height: u32, format: acacia_image::ImageFormat, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = acacia_image::ATEX_MAGIC.to_vec();
    for value in [
        acacia_image::ATEX_VERSION,
        width,
        height,
        format.stable_id(),
        1,
        pixels.len() as u32,
    ] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(pixels);
    bytes
}

/// [`input_canvas`] over [`PICTURE_DOC`] on a window that draws pictures or
/// not, with `cursor.png` in the catalog and, when `texture` is given, already
/// loaded from it. Nothing serves the key's file, so a picture not loaded here
/// never loads.
fn picture_canvas(custom_images: bool, texture: Option<&[u8]>) -> World {
    let (mut world, _entity) = input_canvas(PICTURE_DOC, 200, 200);
    world.insert_resource(acacia_window::PointerCapabilities {
        icons: true,
        custom_images,
        ..acacia_window::PointerCapabilities::default()
    });
    let id = acacia_core::AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(acacia_image::ImageLoader);
    let mut catalog = acacia_loader::DevelopmentCatalog::new();
    catalog.register(id, "acacia.image.texture", "cursor.atex", Some("cursor.png"));
    server.add_catalog(catalog);
    if let Some(bytes) = texture {
        let handle = server.load_from_bytes::<acacia_image::Texture>(id, bytes);
        assert!(handle.get().is_some(), "{:?}", acacia_loader::engine::handle_error(&handle));
    }
    world.insert_resource(server);
    world
}

/// The shapes and pictures asked of the window so far, in order.
fn pointer_commands(world: &World) -> Vec<acacia_window::WindowCommand> {
    world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .filter(|command| {
            matches!(
                command,
                acacia_window::WindowCommand::SetCursorIcon { .. }
                    | acacia_window::WindowCommand::SetCursorImage { .. }
            )
        })
        .cloned()
        .collect()
}

/// [`PICTURE_PIXELS`] as the window is asked to draw them.
fn the_picture() -> acacia_window::WindowCommand {
    acacia_window::WindowCommand::SetCursorImage {
        id: PRIMARY_WINDOW_ID,
        image: acacia_window::WindowCursorImage::new(PICTURE_PIXELS.into(), 2, 2, [1, 1])
            .expect("a two by two picture is one a window can draw"),
    }
}

/// `icon`, as the window is asked for it.
fn the_shape(icon: acacia_window::CursorIcon) -> acacia_window::WindowCommand {
    acacia_window::WindowCommand::SetCursorIcon {
        id: PRIMARY_WINDOW_ID,
        icon,
    }
}

#[test]
fn a_loaded_picture_reaches_a_window_that_can_draw_it() {
    let texture = atex(2, 2, acacia_image::ImageFormat::Rgba8, &PICTURE_PIXELS);
    let mut world = picture_canvas(true, Some(&texture));

    cursor_frame(&mut world, [40.0, 40.0], false);

    assert_eq!(
        pointer_commands(&world),
        vec![the_picture()],
        "the picture's pixels and hotspot reach the window in place of a shape"
    );
}

#[test]
fn a_picture_still_loading_shows_its_fallback() {
    let mut world = picture_canvas(true, None);

    cursor_frame(&mut world, [40.0, 40.0], false);

    assert_eq!(
        pointer_commands(&world),
        vec![the_shape(acacia_window::CursorIcon::Pointer)],
        "until the picture loads, the window shows the shape named after it"
    );
}

#[test]
fn a_window_that_draws_no_pictures_shows_the_fallback() {
    let texture = atex(2, 2, acacia_image::ImageFormat::Rgba8, &PICTURE_PIXELS);
    let mut world = picture_canvas(false, Some(&texture));

    cursor_frame(&mut world, [40.0, 40.0], false);

    assert_eq!(
        pointer_commands(&world),
        vec![the_shape(acacia_window::CursorIcon::Pointer)],
        "a window that cannot draw a picture is asked for the shape instead"
    );
}

#[test]
fn a_picture_no_window_could_draw_shows_the_fallback() {
    let textures = [
        ("too wide", atex(257, 1, acacia_image::ImageFormat::Rgba8, &[255; 257 * 4])),
        ("too tall", atex(1, 257, acacia_image::ImageFormat::Rgba8, &[255; 257 * 4])),
        ("block compressed", atex(4, 4, acacia_image::ImageFormat::Bc7, &[0; 16])),
    ];
    for (why, texture) in textures {
        let mut world = picture_canvas(true, Some(&texture));

        cursor_frame(&mut world, [40.0, 40.0], false);

        assert_eq!(
            pointer_commands(&world),
            vec![the_shape(acacia_window::CursorIcon::Pointer)],
            "a picture {why} for a window shows the shape named after it"
        );
    }
}

#[test]
fn a_picture_the_window_holds_is_not_asked_for_again() {
    let texture = atex(2, 2, acacia_image::ImageFormat::Rgba8, &PICTURE_PIXELS);
    let mut world = picture_canvas(true, Some(&texture));

    cursor_frame(&mut world, [40.0, 40.0], false);
    settle_window(&mut world);
    cursor_frame(&mut world, [50.0, 30.0], false);

    assert!(
        pointer_commands(&world).is_empty(),
        "a window is told what to become, not told again what it already is"
    );
}

#[test]
fn leaving_a_picture_puts_a_shape_back() {
    let texture = atex(2, 2, acacia_image::ImageFormat::Rgba8, &PICTURE_PIXELS);
    for (position, icon) in [
        ([40.0, 140.0], acacia_window::CursorIcon::Pointer),
        ([140.0, 40.0], acacia_window::CursorIcon::Default),
    ] {
        let mut world = picture_canvas(true, Some(&texture));
        cursor_frame(&mut world, [40.0, 40.0], false);
        settle_window(&mut world);

        cursor_frame(&mut world, position, false);

        assert_eq!(
            pointer_commands(&world),
            vec![the_shape(icon)],
            "a shape replaces the picture, even the one a picture leaves behind"
        );
        settle_window(&mut world);
        assert_eq!(world.resource::<WindowState>().cursor_image, None);
    }
}

#[test]
fn a_picture_shown_again_is_not_converted_again() {
    let texture = atex(2, 2, acacia_image::ImageFormat::Rgba8, &PICTURE_PIXELS);
    let mut world = picture_canvas(true, Some(&texture));
    let held = |world: &World| {
        world
            .resource::<WindowState>()
            .cursor_image
            .clone()
            .expect("the window holds the picture")
    };

    cursor_frame(&mut world, [40.0, 40.0], false);
    settle_window(&mut world);
    let first = held(&world);
    cursor_frame(&mut world, [140.0, 40.0], false);
    settle_window(&mut world);
    cursor_frame(&mut world, [40.0, 40.0], false);
    settle_window(&mut world);

    assert!(
        std::sync::Arc::ptr_eq(&first.rgba, &held(&world).rgba),
        "a picture is converted once per texture, not once per frame it shows"
    );
}

#[test]
fn a_picture_at_the_maximum_cursor_size_reaches_the_window() {
    let pixels = vec![255u8; 256 * 256 * 4];
    let texture = atex(256, 256, acacia_image::ImageFormat::Rgba8, &pixels);
    let mut world = picture_canvas(true, Some(&texture));

    cursor_frame(&mut world, [40.0, 40.0], false);

    let expected = acacia_window::WindowCommand::SetCursorImage {
        id: PRIMARY_WINDOW_ID,
        image: acacia_window::WindowCursorImage::new(pixels.into(), 256, 256, [1, 1])
            .expect("256x256 is within the maximum cursor size"),
    };
    assert_eq!(
        pointer_commands(&world),
        vec![expected],
        "a 256x256 picture is within the maximum cursor size and reaches the window"
    );
}
