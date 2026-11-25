//! `.svg` importer.
//!
//! Source format: an SVG document, as far as usvg reads one. The import
//! settles everything SVG leaves to a renderer -- stylesheets, `use`
//! references, units, the view box, transforms, strokes and dashes -- and
//! writes what is left as closed outlines filled with one colour each, so the
//! runtime paints a drawing by filling paths and never parses SVG.
//!
//! Only solid colours have a fill at runtime. Anything else a drawing asks
//! for -- gradients, patterns, embedded images, text, clip paths, masks,
//! filters -- is left out, and the import names it in a warning so the author
//! knows the drawing lost it. A translucent group lends its opacity to each
//! shape in it, which matches the group wherever its shapes do not overlap.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};
use acacia_core::Asset;
use acacia_ui_core::{UI_VECTOR_IMAGE_SCHEMA_VERSION, UiVectorImage, UiVectorShape};
use usvg::tiny_skia_path::{self, PathSegment, PathStroker};

pub struct VectorImageImporter;

impl Importer for VectorImageImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "vector-image",
            format!("usvg-0.50-solid-outlines/schema-{UI_VECTOR_IMAGE_SCHEMA_VERSION}"),
            "acacia-ui",
            ["svg"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
        Ok(acacia_asset::ImportAnalysis::new(
            self.metadata().algorithm_version,
        )?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let (image, left_out) = vector_image(&fs::read(ctx.source_path())?)?;
        if !left_out.is_empty() {
            tracing::warn!(
                source = ctx.source_path(),
                "the drawing has no runtime fill for its {}, which are left out",
                left_out.into_iter().collect::<Vec<_>>().join(", ")
            );
        }
        let bytes = image
            .to_bytes()
            .map_err(|error| AssetRegistryError::Import(error.to_string()))?;

        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, bytes)?;

        Ok(ImportResult::single(
            ctx.asset_id(),
            UiVectorImage::TYPE_NAME,
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

/// The drawing an SVG `source` describes, and what it asked for that has no
/// runtime fill.
fn vector_image(
    source: &[u8],
) -> Result<(UiVectorImage, BTreeSet<&'static str>), AssetRegistryError> {
    let options = usvg::Options {
        // An import reads one file. An `<image>` is left out rather than read
        // from wherever it points, embedded or not.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_data(source, &options)
        .map_err(|error| AssetRegistryError::Import(format!("not an SVG drawing: {error}")))?;
    let mut outlines = Outlines::default();
    outlines.group(tree.root(), 1.0);
    let image = UiVectorImage {
        size: [tree.size().width(), tree.size().height()],
        shapes: outlines.shapes,
    };
    Ok((image, outlines.left_out))
}

#[derive(Default)]
struct Outlines {
    shapes: Vec<UiVectorShape>,
    left_out: BTreeSet<&'static str>,
}

impl Outlines {
    fn group(&mut self, group: &usvg::Group, opacity: f32) {
        if group.clip_path().is_some() {
            self.left_out.insert("clip paths");
        }
        if group.mask().is_some() {
            self.left_out.insert("masks");
        }
        if !group.filters().is_empty() {
            self.left_out.insert("filters");
        }
        let opacity = opacity * group.opacity().get();
        for node in group.children() {
            match node {
                usvg::Node::Group(child) => self.group(child, opacity),
                usvg::Node::Path(path) => self.path(path, opacity),
                usvg::Node::Image(_) => {
                    self.left_out.insert("images");
                }
                usvg::Node::Text(_) => {
                    self.left_out.insert("text");
                }
            }
        }
    }

    fn path(&mut self, path: &usvg::Path, opacity: f32) {
        if !path.is_visible() {
            return;
        }
        let transform = path.abs_transform();
        let fill = |outlines: &mut Self| {
            if let Some(fill) = path.fill() {
                let outline = path.data().clone().transform(transform);
                let even_odd = fill.rule() == usvg::FillRule::EvenOdd;
                outlines.shape(
                    fill.paint(),
                    fill.opacity().get() * opacity,
                    even_odd,
                    outline,
                );
            }
        };
        let stroke = |outlines: &mut Self| {
            if let Some(stroke) = path.stroke() {
                let outline = stroke_outline(path.data(), &stroke.to_tiny_skia(), transform);
                outlines.shape(
                    stroke.paint(),
                    stroke.opacity().get() * opacity,
                    false,
                    outline,
                );
            }
        };
        match path.paint_order() {
            usvg::PaintOrder::FillAndStroke => {
                fill(self);
                stroke(self);
            }
            usvg::PaintOrder::StrokeAndFill => {
                stroke(self);
                fill(self);
            }
        }
    }

    fn shape(
        &mut self,
        paint: &usvg::Paint,
        alpha: f32,
        even_odd: bool,
        outline: Option<tiny_skia_path::Path>,
    ) {
        let usvg::Paint::Color(color) = paint else {
            self.left_out.insert("gradients and patterns");
            return;
        };
        let Some(outline) = outline else { return };
        // A flat outline -- the fill a `<line>` gets by default -- covers
        // nothing.
        let bounds = outline.bounds();
        if alpha <= 0.0 || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
            return;
        }
        self.shapes.push(UiVectorShape {
            path: path_data(&outline),
            even_odd,
            color: [
                f32::from(color.red) / 255.0,
                f32::from(color.green) / 255.0,
                f32::from(color.blue) / 255.0,
                alpha,
            ],
        });
    }
}

/// The outline a stroke covers, dashed first, in the drawing's pixels. It is
/// stroked before it is transformed, so a scaled stroke widens as SVG says,
/// at the precision the transform will magnify it to.
fn stroke_outline(
    path: &tiny_skia_path::Path,
    stroke: &tiny_skia_path::Stroke,
    transform: tiny_skia_path::Transform,
) -> Option<tiny_skia_path::Path> {
    let resolution = PathStroker::compute_resolution_scale(&transform);
    let dashed = match &stroke.dash {
        Some(dash) => path.dash(dash, resolution)?,
        None => path.clone(),
    };
    dashed.stroke(stroke, resolution)?.transform(transform)
}

/// `path` as absolute SVG path data.
fn path_data(path: &tiny_skia_path::Path) -> String {
    let segments: Vec<String> = path
        .segments()
        .map(|segment| match segment {
            PathSegment::MoveTo(to) => format!("M {} {}", to.x, to.y),
            PathSegment::LineTo(to) => format!("L {} {}", to.x, to.y),
            PathSegment::QuadTo(control, to) => {
                format!("Q {} {} {} {}", control.x, control.y, to.x, to.y)
            }
            PathSegment::CubicTo(first, second, to) => format!(
                "C {} {} {} {} {} {}",
                first.x, first.y, second.x, second.y, to.x, to.y
            ),
            PathSegment::Close => "Z".to_owned(),
        })
        .collect();
    segments.join(" ")
}

#[cfg(test)]
#[path = "tests/vector_image_importer/mod.rs"]
mod tests;
