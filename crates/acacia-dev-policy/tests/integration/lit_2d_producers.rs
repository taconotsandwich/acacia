//! Every producer that renders into the lit 2D pass (`sprite_color` +
//! `sprite_normal`) must write its effective `SortLayer` index as `f32` into
//! `@location(1).a` (`SPRITE_NORMAL_FORMAT`) with `blend: None` (never
//! blended) and discard `alpha <= 0.0` fragments so transparent margins never
//! clobber lower layers.
//!
//! This guard walks every shipped workspace Rust target via `syn` and fails
//! if any new crate targets `SPRITE_NORMAL_FORMAT`/`SPRITE_NORMAL_TARGET` or
//! registers a `RenderDrawContributor2D`, or if any `ColorTargetState` for
//! `SPRITE_NORMAL_FORMAT` enables blending.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use acacia_dev_catalog::source_modules::{is_test_attribute, requires_test, walk};
use syn::{
    Attribute, Expr, ExprCall, ExprPath, ExprStruct, ImplItem, Item, Member, TraitItem,
    visit::{self, Visit},
};

use crate::zones;

/// Crates verified to produce the lit 2D pass with unblended `SortLayer`
/// writes in `@location(1).a` and zero-alpha fragment discard:
/// - `acacia-render2d`: sprites (`sprite_lit.wgsl`; custom sprite materials
///   mask `@location(1)` with `ColorWrites::empty()` and count as layer 0).
/// - `acacia-tilemap`: `Tilemap2D` (`tilemap.wgsl`, `acacia::tilemap2d`).
/// - `acacia-terrain2d`: `Terrain2D` (`terrain2d.wgsl`, `acacia::terrain2d`).
/// - `acacia-animation2d`: `SkeletonRenderer` (`skeleton2d.wgsl`, `acacia::skeleton2d`).
///
/// World text, world UI, and particles do not draw into the lit 2D pass.
/// Adding a new producer here requires writing `f32(sort_layer)` into
/// `@location(1).a` with `blend: None`, discarding `alpha <= 0.0`, and adding
/// a real-GPU sort-layer pixel test.
const VERIFIED_LIT_2D_PRODUCERS: [&str; 4] = [
    "acacia-animation2d",
    "acacia-render2d",
    "acacia-terrain2d",
    "acacia-tilemap",
];

#[test]
fn lit_2d_producers_are_inventoried_and_never_blend_normal_target() {
    let metadata = zones::metadata();
    let root = metadata.workspace_root.as_std_path();
    let mut producers = BTreeSet::new();
    let mut blended_normal_targets = Vec::new();

    for package in metadata.workspace_packages() {
        let roots = package
            .targets
            .iter()
            .filter(|target| !(target.is_test() || target.is_bench() || target.is_example()))
            .map(|target| {
                target
                    .src_path
                    .as_std_path()
                    .strip_prefix(root)
                    .expect("workspace member target lies inside workspace")
                    .to_path_buf()
            })
            .collect::<Vec<PathBuf>>();
        if roots.is_empty() {
            continue;
        }
        let read = |path: &Path| fs::read_to_string(root.join(path)).ok();
        let tree = walk(&roots, read);
        assert!(
            tree.errors.is_empty(),
            "module walk failed for {}:\n{}",
            package.name,
            tree.errors.into_iter().collect::<Vec<_>>().join("\n")
        );
        let files = tree
            .placements
            .iter()
            .filter(|placement| !placement.test_only)
            .map(|placement| placement.file.as_path())
            .collect::<BTreeSet<_>>();

        for file in files {
            let source = read(file).expect("the walk read every file it placed");
            let findings = inspect_lit_2d_source(&source);
            if findings.is_lit_2d_producer {
                producers.insert(package.name.to_string());
            }
            if findings.blended_normal_targets > 0 {
                blended_normal_targets.push(format!("{}: {}", file.display(), findings.blended_normal_targets));
            }
        }
    }

    let expected: BTreeSet<String> = VERIFIED_LIT_2D_PRODUCERS.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(
        producers, expected,
        "lit 2D pass producers changed (expected {expected:?}, found {producers:?}); \
         every lit 2D producer must write f32(sort_layer) into @location(1).a with blend: None, \
         discard alpha <= 0.0, add a GPU sort-layer test, and update VERIFIED_LIT_2D_PRODUCERS"
    );
    assert!(
        blended_normal_targets.is_empty(),
        "SPRITE_NORMAL_FORMAT ColorTargetState must never enable blending (sort_layer in normal.a \
         must be written by replace):\n{}",
        blended_normal_targets.join("\n")
    );
}

#[test]
fn the_lit_2d_guard_detects_new_producers_and_blended_normal_targets() {
    let clean = inspect_lit_2d_source("fn draw() { let x = 1; }");
    assert!(!clean.is_lit_2d_producer);
    assert_eq!(clean.blended_normal_targets, 0);

    let new_normal_format = inspect_lit_2d_source(concat!(
        "fn pipe() -> ColorTargetState { ColorTargetState { ",
        "format: SPRITE_NORMAL_FORMAT, blend: None, write_mask: ColorWrites::ALL } }",
    ));
    assert!(new_normal_format.is_lit_2d_producer);
    assert_eq!(new_normal_format.blended_normal_targets, 0);

    let new_normal_target = inspect_lit_2d_source("fn pass(b: &mut B) { b.write_color(SPRITE_NORMAL_TARGET); }");
    assert!(new_normal_target.is_lit_2d_producer);

    let new_contributor = inspect_lit_2d_source(
        "const C: RenderDrawContributor2D = RenderDrawContributor2D::new(\"acacia::world_text\", collect, submit);",
    );
    assert!(new_contributor.is_lit_2d_producer);

    let blended_normal = inspect_lit_2d_source(concat!(
        "fn bad() -> ColorTargetState { ColorTargetState { ",
        "format: acacia_render2d::pipeline::SPRITE_NORMAL_FORMAT, ",
        "blend: Some(BlendState::ALPHA_BLENDING), write_mask: ColorWrites::ALL } }",
    ));
    assert!(blended_normal.is_lit_2d_producer);
    assert_eq!(blended_normal.blended_normal_targets, 1);

    let test_only = inspect_lit_2d_source(concat!(
        "#[cfg(test)] mod tests { fn t() { let _ = SPRITE_NORMAL_FORMAT; ",
        "let _ = RenderDrawContributor2D::new(\"x\", a, b); } }",
    ));
    assert!(!test_only.is_lit_2d_producer);
    assert_eq!(test_only.blended_normal_targets, 0);
}

#[derive(Default)]
struct Lit2DSourceFindings {
    is_lit_2d_producer: bool,
    blended_normal_targets: usize,
}

fn inspect_lit_2d_source(source: &str) -> Lit2DSourceFindings {
    let mut findings = Lit2DSourceFindings::default();
    match syn::parse_file(source) {
        Ok(file) => findings.visit_file(&file),
        Err(error) => match syn::parse_str::<Expr>(source) {
            Ok(expr) => findings.visit_expr(&expr),
            Err(_) => panic!("cannot parse shipped source: {error}"),
        },
    }
    findings
}

impl<'ast> Visit<'ast> for Lit2DSourceFindings {
    fn visit_file(&mut self, file: &'ast syn::File) {
        if !test_only(&file.attrs) {
            visit::visit_file(self, file);
        }
    }

    fn visit_item(&mut self, item: &'ast Item) {
        if !test_only(item_attrs(item)) {
            visit::visit_item(self, item);
        }
    }

    fn visit_impl_item(&mut self, item: &'ast ImplItem) {
        let attrs = match item {
            ImplItem::Const(item) => &item.attrs,
            ImplItem::Fn(item) => &item.attrs,
            ImplItem::Type(item) => &item.attrs,
            ImplItem::Macro(item) => &item.attrs,
            _ => &Vec::new(),
        };
        if !test_only(attrs) {
            visit::visit_impl_item(self, item);
        }
    }

    fn visit_trait_item(&mut self, item: &'ast TraitItem) {
        let attrs = match item {
            TraitItem::Const(item) => &item.attrs,
            TraitItem::Fn(item) => &item.attrs,
            TraitItem::Type(item) => &item.attrs,
            TraitItem::Macro(item) => &item.attrs,
            _ => &Vec::new(),
        };
        if !test_only(attrs) {
            visit::visit_trait_item(self, item);
        }
    }

    fn visit_expr_path(&mut self, path: &'ast ExprPath) {
        if let Some(last) = path.path.segments.last() {
            let ident = last.ident.to_string();
            if ident == "SPRITE_NORMAL_FORMAT" || ident == "SPRITE_NORMAL_TARGET" {
                self.is_lit_2d_producer = true;
            }
        }
        visit::visit_expr_path(self, path);
    }

    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if let Expr::Path(func) = &*call.func {
            let segs: Vec<String> = func.path.segments.iter().map(|s| s.ident.to_string()).collect();
            if segs.len() >= 2 && segs[segs.len() - 2] == "RenderDrawContributor2D" && segs[segs.len() - 1] == "new" {
                self.is_lit_2d_producer = true;
            }
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_struct(&mut self, expr: &'ast ExprStruct) {
        let is_color_target = expr
            .path
            .segments
            .last()
            .is_some_and(|seg| seg.ident == "ColorTargetState");
        if is_color_target {
            let mut targets_normal = false;
            let mut blend_is_none = false;
            for field in &expr.fields {
                let Member::Named(name) = &field.member else {
                    continue;
                };
                if name == "format" && expr_references_ident(&field.expr, "SPRITE_NORMAL_FORMAT") {
                    targets_normal = true;
                }
                if name == "blend" && expr_is_none(&field.expr) {
                    blend_is_none = true;
                }
            }
            if targets_normal && !blend_is_none {
                self.blended_normal_targets += 1;
            }
        }
        visit::visit_expr_struct(self, expr);
    }
}

fn expr_references_ident(expr: &Expr, target: &str) -> bool {
    match expr {
        Expr::Path(path) => path.path.segments.last().is_some_and(|seg| seg.ident == target),
        Expr::Group(group) => expr_references_ident(&group.expr, target),
        Expr::Paren(paren) => expr_references_ident(&paren.expr, target),
        _ => false,
    }
}

fn expr_is_none(expr: &Expr) -> bool {
    match expr {
        Expr::Path(path) => path.path.segments.last().is_some_and(|seg| seg.ident == "None"),
        Expr::Group(group) => expr_is_none(&group.expr),
        Expr::Paren(paren) => expr_is_none(&paren.expr),
        _ => false,
    }
}

fn test_only(attrs: &[Attribute]) -> bool {
    attrs
        .iter()
        .any(|attribute| requires_test(attribute) || is_test_attribute(attribute))
}

fn item_attrs(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::ExternCrate(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::ForeignMod(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::TraitAlias(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Union(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        _ => &[],
    }
}
