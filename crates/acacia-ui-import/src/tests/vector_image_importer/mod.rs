use super::*;
use acacia_core::AssetId;

const DRAWING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20" viewBox="0 0 20 10">
  <rect x="1" y="1" width="4" height="4" fill="#ff0000" fill-opacity="0.5"/>
  <g opacity="0.5" transform="translate(10 0)">
    <path d="M 0 0 L 6 0 L 6 6 L 0 6 Z M 2 2 L 4 2 L 4 4 L 2 4 Z" fill="#0000ff" fill-rule="evenodd"/>
    <line x1="0" y1="8" x2="8" y2="8" stroke="#00ff00" stroke-width="2"/>
  </g>
</svg>"##;

#[test]
fn a_drawing_becomes_its_filled_outlines_in_its_natural_pixels() {
    let (image, left_out) = vector_image(DRAWING.as_bytes()).unwrap();
    assert!(left_out.is_empty());
    assert_eq!(image.size, [40.0, 20.0]);
    let colors: Vec<_> = image.shapes.iter().map(|shape| shape.color).collect();
    assert_eq!(
        colors,
        [
            [1.0, 0.0, 0.0, 0.5],
            [0.0, 0.0, 1.0, 0.5],
            [0.0, 1.0, 0.0, 0.5]
        ]
    );
    let rules: Vec<_> = image.shapes.iter().map(|shape| shape.even_odd).collect();
    assert_eq!(rules, [false, true, false]);

    // The view box doubles everything: the rect's corner lands at (2, 2) and
    // the stroke, two units wide, covers four pixels either side of its line.
    assert!(image.shapes[0].path.starts_with("M 2 2 "));
    let stroke = bounds(&image.shapes[2].path);
    assert_eq!(stroke, [20.0, 14.0, 36.0, 18.0]);
}

#[test]
fn a_dashed_stroke_is_one_outline_per_dash() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="4">
  <line x1="0" y1="2" x2="10" y2="2" stroke="black" stroke-dasharray="2 2"/>
</svg>"##;
    let (image, _) = vector_image(svg.as_bytes()).unwrap();
    assert_eq!(image.shapes.len(), 1);
    assert_eq!(image.shapes[0].path.matches('M').count(), 3);
}

#[test]
fn paint_the_runtime_cannot_fill_is_left_out_and_named() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
  <defs>
    <linearGradient id="fade"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient>
    <clipPath id="half"><rect width="5" height="10"/></clipPath>
  </defs>
  <rect width="10" height="10" fill="url(#fade)"/>
  <g clip-path="url(#half)"><rect width="10" height="10" fill="black"/></g>
</svg>"##;
    let (image, left_out) = vector_image(svg.as_bytes()).unwrap();
    assert_eq!(image.shapes.len(), 1);
    assert_eq!(
        left_out.into_iter().collect::<Vec<_>>(),
        ["clip paths", "gradients and patterns"]
    );
}

#[test]
fn bytes_that_are_not_svg_are_refused() {
    assert!(vector_image(b"not a drawing").is_err());
    assert!(vector_image(&[0x1f, 0x8b, 0, 0]).is_err());
}

#[test]
fn an_import_writes_the_drawing_the_runtime_loads() {
    let source_dir = tempfile::tempdir().unwrap();
    let output_dir = tempfile::tempdir().unwrap();
    let source = source_dir.path().join("icon.svg");
    fs::write(&source, DRAWING).unwrap();
    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy(),
        output_dir.path().to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
    );
    let imported = VectorImageImporter.execute(&ctx, &mut ()).unwrap();
    let output = &imported.outputs[0];
    assert_eq!(output.asset_id, ctx.asset_id());
    assert_eq!(output.type_name, UiVectorImage::TYPE_NAME);
    let loaded = UiVectorImage::from_bytes(&fs::read(ctx.output_path(ctx.asset_id())).unwrap());
    assert_eq!(loaded.unwrap(), vector_image(DRAWING.as_bytes()).unwrap().0);
}

#[test]
fn svg_sources_belong_to_the_vector_image_importer_alone() {
    let claims = |metadata: ImporterMetadata| {
        metadata
            .extensions
            .iter()
            .any(|extension| extension == "svg")
    };
    assert!(claims(VectorImageImporter.metadata()));
    let mut extensions = acacia_import_core::copy_importer::CopyImporterExtensions::default();
    crate::register_copy_importer_extensions(&mut extensions);
    let copy = acacia_import_core::copy_importer::CopyImporter::new(extensions);
    assert!(!claims(copy.metadata()));
}

/// The box `[left, top, right, bottom]` the points of absolute path data span.
fn bounds(data: &str) -> [f32; 4] {
    let numbers: Vec<f32> = data
        .split_whitespace()
        .filter_map(|token| token.parse().ok())
        .collect();
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for point in numbers.as_chunks::<2>().0 {
        bounds = [
            bounds[0].min(point[0]),
            bounds[1].min(point[1]),
            bounds[2].max(point[0]),
            bounds[3].max(point[1]),
        ];
    }
    bounds.map(f32::round)
}
