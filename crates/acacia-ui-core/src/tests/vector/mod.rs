use super::*;
use acacia_core::Color;
fn drawing() -> UIVectorImage {
    UIVectorImage {
        size: [24.0, 16.0],
        shapes: vec![
            UIVectorShape {
                path: "M 0 0 L 24 0 L 24 16 Z".into(),
                even_odd: false,
                color: Color::new(1.0, 0.0, 0.0, 0.5),
            },
            UIVectorShape {
                path: "M 2 2 L 8 2 L 8 8 L 2 8 Z M 4 4 L 6 4 L 6 6 L 4 6 Z".into(),
                even_odd: true,
                color: Color::new(0.0, 0.0, 1.0, 1.0),
            },
        ],
    }
}

#[test]
fn an_imported_drawing_loads_back_as_the_shapes_it_was_written_with() {
    let image = drawing();
    let bytes = image.to_bytes().unwrap();
    assert_eq!(UIVectorImage::from_bytes(&bytes).unwrap(), image);
    let loaded = UIVectorImageLoader
        .load(&bytes, &mut LoadContext::new(acacia_core::AssetId::new()))
        .unwrap();
    assert_eq!(loaded, image);
}

#[test]
fn a_drawing_paint_could_not_fit_or_blend_is_refused_both_ways() {
    let mut empty = drawing();
    empty.size = [0.0, 16.0];
    assert!(matches!(empty.to_bytes(), Err(UIVectorImageError::Invalid(_))));
    let mut unblendable = drawing();
    unblendable.shapes[1].color.a = f32::NAN;
    assert!(matches!(unblendable.to_bytes(), Err(UIVectorImageError::Invalid(_))));

    // Bytes written by some other writer are checked on the way in too.
    let bytes = typed_payload::encode(
        UIVectorImage::TYPE_NAME,
        &PayloadRef {
            schema_version: UI_VECTOR_IMAGE_SCHEMA_VERSION,
            image: &empty,
        },
    )
    .unwrap();
    assert!(matches!(
        UIVectorImage::from_bytes(&bytes),
        Err(UIVectorImageError::Invalid(_))
    ));
}

#[test]
fn bytes_of_another_schema_or_type_are_not_a_drawing() {
    let image = drawing();
    let later = typed_payload::encode(
        UIVectorImage::TYPE_NAME,
        &PayloadRef {
            schema_version: UI_VECTOR_IMAGE_SCHEMA_VERSION + 1,
            image: &image,
        },
    )
    .unwrap();
    assert!(matches!(
        UIVectorImage::from_bytes(&later),
        Err(UIVectorImageError::UnsupportedSchemaVersion { found, expected })
            if found == UI_VECTOR_IMAGE_SCHEMA_VERSION + 1 && expected == UI_VECTOR_IMAGE_SCHEMA_VERSION
    ));
    let other = typed_payload::encode("acacia.loader.bytes", &image.size).unwrap();
    assert!(matches!(
        UIVectorImage::from_bytes(&other),
        Err(UIVectorImageError::Decode(_))
    ));
}

#[test]
fn the_loader_reads_what_an_svg_import_wrote() {
    assert_eq!(UIVectorImageLoader.extensions(), ["svg"]);
}
