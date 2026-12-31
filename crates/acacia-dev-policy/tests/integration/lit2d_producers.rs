//! Guard for the lit 2D pass (`sprite_color` + `sprite_normal`).
//!
//! What this AST test proves across every shipped (non-test, non-bench,
//! non-example) workspace Rust target walked via `source_modules::walk`:
//! 1. **Per-crate producer inventory:** the exact set of crates whose non-test
//!    Rust sources reference `SPRITE_NORMAL_FORMAT`, `SPRITE_NORMAL_TARGET`,
//!    or `RenderDrawContributor2D::new` matches [`VERIFIED_LIT_2D_PRODUCERS`].
//! 2. **No blended normal attachment:** no direct `ColorTargetState` literal
//!    with `format: SPRITE_NORMAL_FORMAT` and no local helper function or
//!    closure called with `SPRITE_NORMAL_FORMAT` enables blending (`blend`
//!    must be `None`).
//!
//! Shader-side guarantees — writing `f32(sort_layer)` into `@location(1).a`
//! and discarding only empty (`alpha <= 0`, `rgb <= 0`) fragments — are not
//! checked by this Rust AST walk; they are proved by the real-GPU tests in
//! `acacia-render-integration` (`render2d_camera_jobs::sort_layers`,
//! `mixed_camera_jobs::lighting`) and `acacia-terrain2d-shader-aot`.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use acacia_dev_catalog::source_modules::{is_test_attribute, requires_test, walk};
use syn::{
    Attribute, Expr, ExprCall, ExprClosure, ExprPath, ExprStruct, FnArg, ImplItem, Item, ItemFn, Local, Member, Pat,
    TraitItem,
    visit::{self, Visit},
};

use crate::zones;

/// Crates inventoried as producers of the lit 2D pass:
/// - `acacia-render2d`: sprites (`sprite_lit.wgsl`; custom sprite materials
///   mask `@location(1)` with `ColorWrites::empty()`, so they keep the sort
///   layer of any lit pixel beneath them and fall back to layer 0 only over
///   empty background).
/// - `acacia-tilemap`: `Tilemap2D` (`tilemap.wgsl`, `acacia::tilemap2d`).
/// - `acacia-terrain2d`: `Terrain2D` (`terrain2d.wgsl`, `acacia::terrain2d`).
/// - `acacia-animation2d`: `SkeletonRenderer` (`skeleton2d.wgsl`, `acacia::skeleton2d`).
///
/// World text, world UI, and particles do not draw into the lit 2D pass.
/// Adding a new producer crate here requires writing `f32(sort_layer)` into
/// `@location(1).a` with `blend: None`, discarding only empty (`alpha <= 0`,
/// `rgb <= 0`) fragments, and adding a real-GPU sort-layer pixel test.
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
         discard empty (alpha <= 0, rgb <= 0) fragments, add a GPU sort-layer test, \
         and update VERIFIED_LIT_2D_PRODUCERS"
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

    let blended_via_closure = inspect_lit_2d_source(concat!(
        "fn bad_closure() { ",
        "let target = |format| ColorTargetState { format, ",
        "blend: Some(BlendState::REPLACE), write_mask: ColorWrites::ALL }; ",
        "let _ = target(SPRITE_NORMAL_FORMAT); }",
    ));
    assert!(blended_via_closure.is_lit_2d_producer);
    assert_eq!(blended_via_closure.blended_normal_targets, 1);

    let blended_via_fn = inspect_lit_2d_source(concat!(
        "fn target(format: TextureFormat) -> ColorTargetState { ",
        "ColorTargetState { format, blend: Some(BlendState::ALPHA_BLENDING), write_mask: ColorWrites::ALL } } ",
        "fn make() { let _ = target(SPRITE_NORMAL_FORMAT); }",
    ));
    assert!(blended_via_fn.is_lit_2d_producer);
    assert_eq!(blended_via_fn.blended_normal_targets, 1);

    let unblended_via_closure = inspect_lit_2d_source(concat!(
        "fn ok_closure() { ",
        "let target = |format| ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL }; ",
        "let _ = target(SPRITE_NORMAL_FORMAT); }",
    ));
    assert!(unblended_via_closure.is_lit_2d_producer);
    assert_eq!(unblended_via_closure.blended_normal_targets, 0);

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
    blended_target_helpers: BTreeSet<String>,
}

fn inspect_lit_2d_source(source: &str) -> Lit2DSourceFindings {
    let mut findings = Lit2DSourceFindings::default();
    match syn::parse_file(source) {
        Ok(file) => {
            let mut helpers = BlendedTargetHelperCollector::default();
            helpers.visit_file(&file);
            findings.blended_target_helpers = helpers.helpers;
            findings.visit_file(&file);
        }
        Err(error) => match syn::parse_str::<Expr>(source) {
            Ok(expr) => {
                let mut helpers = BlendedTargetHelperCollector::default();
                helpers.visit_expr(&expr);
                findings.blended_target_helpers = helpers.helpers;
                findings.visit_expr(&expr);
            }
            Err(_) => panic!("cannot parse shipped source: {error}"),
        },
    }
    findings
}

/// First pass: finds local helper functions and closures that accept a format
/// parameter and build a `ColorTargetState` whose `blend` is not `None`.
#[derive(Default)]
struct BlendedTargetHelperCollector {
    helpers: BTreeSet<String>,
}

impl<'ast> Visit<'ast> for BlendedTargetHelperCollector {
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

    fn visit_item_fn(&mut self, func: &'ast ItemFn) {
        if test_only(&func.attrs) {
            return;
        }
        let params: BTreeSet<String> = func
            .sig
            .inputs
            .iter()
            .filter_map(|arg| match arg {
                FnArg::Typed(pat_ty) => pat_ident_name(&pat_ty.pat),
                FnArg::Receiver(_) => None,
            })
            .collect();
        if !params.is_empty() && block_builds_blended_target_for_param(&func.block, &params) {
            self.helpers.insert(func.sig.ident.to_string());
        }
        visit::visit_item_fn(self, func);
    }

    fn visit_local(&mut self, local: &'ast Local) {
        if let Some(init) = &local.init
            && let Some(name) = pat_ident_name(&local.pat)
            && let Some(closure) = unwrap_closure(&init.expr)
        {
            let params: BTreeSet<String> = closure.inputs.iter().filter_map(pat_ident_name).collect();
            if !params.is_empty() && expr_builds_blended_target_for_param(&closure.body, &params) {
                self.helpers.insert(name);
            }
        }
        visit::visit_local(self, local);
    }
}

fn unwrap_closure(expr: &Expr) -> Option<&ExprClosure> {
    match expr {
        Expr::Closure(closure) => Some(closure),
        Expr::Group(group) => unwrap_closure(&group.expr),
        Expr::Paren(paren) => unwrap_closure(&paren.expr),
        _ => None,
    }
}

fn pat_ident_name(pat: &Pat) -> Option<String> {
    match pat {
        Pat::Ident(ident) => Some(ident.ident.to_string()),
        Pat::Type(pat_ty) => pat_ident_name(&pat_ty.pat),
        Pat::Reference(pat_ref) => pat_ident_name(&pat_ref.pat),
        _ => None,
    }
}

struct BlendedTargetParamFinder<'a> {
    params: &'a BTreeSet<String>,
    found: bool,
}

impl<'ast> Visit<'ast> for BlendedTargetParamFinder<'_> {
    fn visit_expr_struct(&mut self, expr: &'ast ExprStruct) {
        let is_color_target = expr
            .path
            .segments
            .last()
            .is_some_and(|seg| seg.ident == "ColorTargetState");
        if is_color_target {
            let mut format_uses_param = false;
            let mut blend_is_none = false;
            for field in &expr.fields {
                let Member::Named(name) = &field.member else {
                    continue;
                };
                if name == "format" && self.params.iter().any(|p| expr_references_ident(&field.expr, p)) {
                    format_uses_param = true;
                }
                if name == "blend" && expr_is_none(&field.expr) {
                    blend_is_none = true;
                }
            }
            if format_uses_param && !blend_is_none {
                self.found = true;
            }
        }
        visit::visit_expr_struct(self, expr);
    }
}

fn block_builds_blended_target_for_param(block: &syn::Block, params: &BTreeSet<String>) -> bool {
    let mut finder = BlendedTargetParamFinder { params, found: false };
    finder.visit_block(block);
    finder.found
}

fn expr_builds_blended_target_for_param(expr: &Expr, params: &BTreeSet<String>) -> bool {
    let mut finder = BlendedTargetParamFinder { params, found: false };
    finder.visit_expr(expr);
    finder.found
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
            if let Some(last) = segs.last()
                && self.blended_target_helpers.contains(last)
                && call
                    .args
                    .iter()
                    .any(|arg| expr_references_ident(arg, "SPRITE_NORMAL_FORMAT"))
            {
                self.blended_normal_targets += 1;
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
