use super::*;
use acacia_core::Asset;
use acacia_ui_core::{UiVectorImage, UiVectorImageLoader, UiVectorShape};

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const LIME: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// An `<img>` 40 by 20 pixels at the canvas's top left, fitted by `fit`.
fn document(fit: &str, src: &str) -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; width: 100%; height: 100%; }}
img {{ display: block; width: 40px; height: 20px; object-fit: {fit}; }}
</style></head><body><img id="icon" src="{src}"></body></html>"#
    )
}

fn shape(path: &str, color: [f32; 4]) -> UiVectorShape {
    UiVectorShape {
        path: path.into(),
        even_odd: false,
        color,
    }
}

/// A server holding `drawing` as the import of `assets/icon.svg`, and an
/// unrelated asset at `assets/photo.png`.
fn served(drawing: &UiVectorImage) -> (AssetServer, acacia_loader::Handle<UiVectorImage>) {
    let id = acacia_core::AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(UiVectorImageLoader);
    let mut catalog = acacia_loader::DevelopmentCatalog::new();
    catalog.register(
        id,
        UiVectorImage::TYPE_NAME,
        "caches/builds/icon.bin",
        Some("assets/icon.svg"),
    );
    catalog.register(
        acacia_core::AssetId::new(),
        "acacia.loader.bytes",
        "caches/builds/photo.bin",
        Some("assets/photo.png"),
    );
    server.add_catalog(catalog);
    let handle = server.load_from_bytes::<UiVectorImage>(id, &drawing.to_bytes().unwrap());
    assert!(handle.get().is_some());
    (server, handle)
}

fn painted(fit: &str, src: &str, drawing: &UiVectorImage) -> World {
    let (mut world, _) = input_canvas(&document(fit, src), 100, 100);
    let (server, _held) = served(drawing);
    world.insert_resource(server);
    ui_paint_system(&mut world);
    world
}

/// The box `[left, top, right, bottom]` the solid inside of the fills in
/// `color` spans.
fn solid_bounds(world: &World, color: [f32; 4]) -> [f32; 4] {
    let list = world.resource::<UiDrawList>();
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for vertex in list.path_vertices.iter() {
        if vertex.radius > 0.0 && vertex.color == color {
            let [x, y] = vertex.position;
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x),
                bounds[3].max(y),
            ];
        }
    }
    bounds
}

fn square(color: [f32; 4]) -> UiVectorImage {
    UiVectorImage {
        size: [10.0, 10.0],
        shapes: vec![shape("M 0 0 L 10 0 L 10 10 L 0 10 Z", color)],
    }
}

#[test]
pub(in crate::systems) fn an_img_naming_a_vector_image_fills_its_drawing_over_its_box() {
    let world = painted("fill", "assets/icon.svg", &square(RED));
    assert_eq!(solid_bounds(&world, RED), [0.0, 0.0, 40.0, 20.0]);
    assert!(
        world.resource::<UiDrawList>().image_instances.is_empty(),
        "a vector image is filled, never sampled"
    );
}

#[test]
pub(in crate::systems) fn cover_cuts_the_drawing_off_at_its_box() {
    // Covering 40 by 20 scales the drawing to 40 by 40 and centres it, so its
    // top quarter lands above the box and its middle half fills it.
    let drawing = UiVectorImage {
        size: [10.0, 10.0],
        shapes: vec![
            shape("M 0 0 H 10 V 2.5 H 0 Z", BLUE),
            shape("M 0 2.5 H 10 V 7.5 H 0 Z", RED),
        ],
    };
    let world = painted("cover", "assets/icon.svg", &drawing);
    assert_eq!(solid_bounds(&world, RED), [0.0, 0.0, 40.0, 20.0]);
    assert!(
        world
            .resource::<UiDrawList>()
            .path_vertices
            .iter()
            .all(|vertex| vertex.color != BLUE),
        "the band the fit pushes out of the box is cut off"
    );
}

#[test]
fn contain_keeps_the_whole_drawing_inside_its_box() {
    let world = painted("contain", "assets/icon.svg", &square(RED));
    assert_eq!(solid_bounds(&world, RED), [10.0, 0.0, 30.0, 20.0]);
}

#[test]
fn a_drawing_imported_again_is_painted_again() {
    let (mut world, _) = input_canvas(&document("fill", "assets/icon.svg"), 100, 100);
    let (server, handle) = served(&square(RED));
    world.insert_resource(server);
    ui_paint_system(&mut world);
    assert_eq!(solid_bounds(&world, RED), [0.0, 0.0, 40.0, 20.0]);

    assert!(handle.reload_with(square(LIME)));
    ui_paint_system(&mut world);
    let list = world.resource::<UiDrawList>();
    assert!(!list.path_vertices.is_empty());
    assert!(list.path_vertices.iter().all(|vertex| vertex.color == LIME));
}

#[test]
fn an_img_naming_any_other_asset_is_still_sampled() {
    let world = painted("fill", "assets/photo.png", &square(RED));
    let list = world.resource::<UiDrawList>();
    assert!(list.path_vertices.is_empty());
    assert_eq!(list.image_instances.len(), 1);
}
