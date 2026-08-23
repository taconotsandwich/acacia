//! Per-function cyclomatic-complexity gate for the git-visible Rust workspace.
//!
//! Every function starts at 1. The counter adds 1 for each `if`, `else if`, or
//! `if let`; each `while` or `while let`; each `for`; each `loop`; every `match`
//! arm, including wildcard arms, plus 1 more for an arm guard; each `&&` and
//! `||` binary operator; each `?` operator; and each `let ... else`. Closure
//! bodies count into the enclosing function, as do async blocks. Nested `fn`
//! items are measured separately and do not count into their parent. Macro
//! invocations are opaque, so their token trees are not walked.
//!
//! Function identities are `<relative path>::<qualified name>`. Free functions
//! use their name, nested functions use `outer::inner`, and impl and trait
//! methods use `Type::method` and `Trait::method`, respectively. Generic
//! arguments are omitted from the containing type name. Rust sources generated
//! by acacia-bindgen are exempt because their committed output is verified
//! separately by `check-bindgen`.

use std::path::{Path, PathBuf};

use syn::{
    visit::{self, Visit},
    BinOp, Block, ExprBinary, ExprForLoop, ExprIf, ExprLoop, ExprMatch, ExprTry, ExprWhile,
    ImplItemFn, ItemFn, ItemImpl, ItemTrait, Local, Macro, TraitItemFn, Type,
};

// Committed ceiling for every measured Rust function. This is a ratchet: lower
// it as the worst functions are simplified, and never raise it. A function over
// the ceiling is complexity debt to split, not a number to relax.
const COMPLEXITY_CEILING: usize = 86;

// These trees are written by acacia-bindgen and verified by `check-bindgen`;
// legitimate regeneration must never trip this ratchet.
const GENERATED_ROOTS: [&str; 2] = [
    "bindings/output",
    "crates/acacia-scripting-core/src/generated",
];

// Functions that predate the complexity gate and still exceed its ceiling.
// Each entry freezes the function at its exact current complexity: growth and
// shrink both fail so the debt can only be paid down, never expanded or
// forgotten. Reducing a function under the ceiling and deleting its entry is
// the sole exit path. Keep sorted by path and then function name.
const LEGACY_OVER_CEILING: &[(&str, &str, usize)] = &[
    (
        "crates/acacia-animation3d/src/graph/descriptor/decode.rs",
        "read_node_descriptor",
        135,
    ),
    (
        "crates/acacia-shader/src/graph_compiler/emit.rs",
        "EmitCtx::emit_node",
        210,
    ),
];

#[derive(Clone, Debug, Eq, PartialEq)]
struct FunctionMeasurement {
    path: PathBuf,
    name: String,
    line: usize,
    complexity: usize,
}

#[derive(Debug, Eq, PartialEq)]
enum Verdict {
    /// Function respects the ceiling, or a legacy function still matches its
    /// recorded complexity.
    Ok,
    /// Non-listed function over the ceiling; it must be split.
    OverCeiling,
    /// Legacy function whose complexity drifted from the frozen value in
    /// either direction. Split it under the ceiling or update its record.
    LegacyDrifted { recorded: usize },
    /// Legacy function now within the ceiling; its stale entry must be deleted.
    LegacyConforms,
}

pub(super) fn complexity(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just complexity".to_string());
    }
    let root = super::workspace_root()?;
    let measurements = workspace_measurements(&root)?;
    let violations = violations(&measurements);
    if violations.is_empty() {
        println!(
            "complexity: all functions respect the cyclomatic complexity ceiling of \
             {COMPLEXITY_CEILING}"
        );
        return Ok(());
    }
    for message in &violations {
        eprintln!("{message}");
    }
    Err(format!("{} complexity violation(s)", violations.len()))
}

fn workspace_measurements(root: &Path) -> Result<Vec<FunctionMeasurement>, String> {
    let mut measurements = Vec::new();
    for relative in source_files(root)? {
        let path = root.join(&relative);
        let source = std::fs::read_to_string(&path)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        let syntax = syn::parse_file(&source)
            .map_err(|error| format!("parse {}: {error}", relative.display()))?;
        measurements.extend(measure_file(&relative, &source, &syntax));
    }
    Ok(measurements)
}

fn measure_file(relative: &Path, source: &str, syntax: &syn::File) -> Vec<FunctionMeasurement> {
    let mut collector = FunctionCollector::default();
    collector.visit_file(syntax);
    assign_lines(source, &mut collector.measurements);
    collector
        .measurements
        .into_iter()
        .map(|measurement| FunctionMeasurement {
            path: relative.to_path_buf(),
            name: measurement.name,
            line: measurement.line,
            complexity: measurement.complexity,
        })
        .collect()
}

fn violations(measurements: &[FunctionMeasurement]) -> Vec<String> {
    let mut violations = Vec::new();
    let mut seen = vec![false; LEGACY_OVER_CEILING.len()];
    for measurement in measurements {
        let index = legacy_index(&measurement.path, &measurement.name);
        if let Some(index) = index {
            seen[index] = true;
        }
        if let Some(message) =
            verdict_message(measurement, verdict_for(index, measurement.complexity))
        {
            violations.push(message);
        }
    }
    for (path, name) in stale_entries(&seen) {
        violations.push(format!(
            "{path}::{name}: no longer present; delete its stale LEGACY_OVER_CEILING entry"
        ));
    }
    violations
}

fn verdict_for(index: Option<usize>, complexity: usize) -> Verdict {
    match index {
        Some(index) => {
            let recorded = LEGACY_OVER_CEILING[index].2;
            if complexity <= COMPLEXITY_CEILING {
                Verdict::LegacyConforms
            } else if complexity == recorded {
                Verdict::Ok
            } else {
                Verdict::LegacyDrifted { recorded }
            }
        }
        None if complexity > COMPLEXITY_CEILING => Verdict::OverCeiling,
        None => Verdict::Ok,
    }
}

fn verdict_message(measurement: &FunctionMeasurement, verdict: Verdict) -> Option<String> {
    let path = measurement.path.display();
    let line = measurement.line;
    let name = &measurement.name;
    let complexity = measurement.complexity;
    match verdict {
        Verdict::Ok => None,
        Verdict::OverCeiling => Some(format!(
            "{path}:{line}: fn {name} has cyclomatic complexity {complexity}, above the ceiling \
             {COMPLEXITY_CEILING}; split it"
        )),
        Verdict::LegacyDrifted { recorded } => Some(format!(
            "{path}:{line}: fn {name} has cyclomatic complexity {complexity}, no longer matching \
             the recorded {recorded}; split it under the ceiling of {COMPLEXITY_CEILING} or \
             update its LEGACY_OVER_CEILING count"
        )),
        Verdict::LegacyConforms => Some(format!(
            "{path}:{line}: fn {name} has cyclomatic complexity {complexity}, within the ceiling \
             of {COMPLEXITY_CEILING}; delete its stale LEGACY_OVER_CEILING entry"
        )),
    }
}

fn stale_entries(seen: &[bool]) -> Vec<(&'static str, &'static str)> {
    LEGACY_OVER_CEILING
        .iter()
        .enumerate()
        .filter(|(index, _)| !seen[*index])
        .map(|(_, (path, name, _))| (*path, *name))
        .collect()
}

fn legacy_index(path: &Path, name: &str) -> Option<usize> {
    LEGACY_OVER_CEILING
        .iter()
        .position(|(entry_path, entry_name, _)| {
            path == Path::new(entry_path) && name == *entry_name
        })
}

fn source_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let files = crate::git_source_files::enumerate(
        root,
        [],
        "list workspace files",
        "git returned a non-UTF-8 workspace path",
        |command| command.output(),
        |relative| {
            let relative = PathBuf::from(relative);
            (root.join(&relative).is_file()
                && relative
                    .extension()
                    .is_some_and(|extension| extension == "rs")
                && !is_exempt(&relative))
            .then_some(relative)
        },
    )?;
    Ok(files.into_iter().collect())
}

fn is_exempt(path: &Path) -> bool {
    GENERATED_ROOTS.iter().any(|root| path.starts_with(root))
}

#[derive(Default)]
struct FunctionCollector {
    owner: Option<String>,
    enclosing: Vec<String>,
    measurements: Vec<CollectedMeasurement>,
}

struct CollectedMeasurement {
    name: String,
    source_name: String,
    line: usize,
    complexity: usize,
}

impl FunctionCollector {
    fn measure(&mut self, source_name: String, block: &Block) {
        let name = if let Some(enclosing) = self.enclosing.last() {
            format!("{enclosing}::{source_name}")
        } else if let Some(owner) = &self.owner {
            format!("{owner}::{source_name}")
        } else {
            source_name.clone()
        };
        let mut counter = ComplexityCounter { complexity: 1 };
        counter.visit_block(block);
        self.measurements.push(CollectedMeasurement {
            name: name.clone(),
            source_name,
            line: 1,
            complexity: counter.complexity,
        });
        self.enclosing.push(name);
        self.visit_block(block);
        self.enclosing.pop();
    }
}

impl<'ast> Visit<'ast> for FunctionCollector {
    fn visit_item_fn(&mut self, function: &'ast ItemFn) {
        self.measure(function.sig.ident.to_string(), &function.block);
    }

    fn visit_item_impl(&mut self, item_impl: &'ast ItemImpl) {
        let previous = self.owner.replace(type_name(&item_impl.self_ty));
        visit::visit_item_impl(self, item_impl);
        self.owner = previous;
    }

    fn visit_impl_item_fn(&mut self, function: &'ast ImplItemFn) {
        self.measure(function.sig.ident.to_string(), &function.block);
    }

    fn visit_item_trait(&mut self, item_trait: &'ast ItemTrait) {
        let previous = self.owner.replace(item_trait.ident.to_string());
        visit::visit_item_trait(self, item_trait);
        self.owner = previous;
    }

    fn visit_trait_item_fn(&mut self, function: &'ast TraitItemFn) {
        if let Some(block) = &function.default {
            self.measure(function.sig.ident.to_string(), block);
        }
    }
}

struct ComplexityCounter {
    complexity: usize,
}

impl<'ast> Visit<'ast> for ComplexityCounter {
    fn visit_expr_if(&mut self, expression: &'ast ExprIf) {
        self.complexity += 1;
        visit::visit_expr_if(self, expression);
    }

    fn visit_expr_while(&mut self, expression: &'ast ExprWhile) {
        self.complexity += 1;
        visit::visit_expr_while(self, expression);
    }

    fn visit_expr_for_loop(&mut self, expression: &'ast ExprForLoop) {
        self.complexity += 1;
        visit::visit_expr_for_loop(self, expression);
    }

    fn visit_expr_loop(&mut self, expression: &'ast ExprLoop) {
        self.complexity += 1;
        visit::visit_expr_loop(self, expression);
    }

    fn visit_expr_match(&mut self, expression: &'ast ExprMatch) {
        self.complexity += expression.arms.len();
        self.complexity += expression
            .arms
            .iter()
            .filter(|arm| arm.guard.is_some())
            .count();
        visit::visit_expr_match(self, expression);
    }

    fn visit_expr_binary(&mut self, expression: &'ast ExprBinary) {
        if matches!(expression.op, BinOp::And(_) | BinOp::Or(_)) {
            self.complexity += 1;
        }
        visit::visit_expr_binary(self, expression);
    }

    fn visit_expr_try(&mut self, expression: &'ast ExprTry) {
        self.complexity += 1;
        visit::visit_expr_try(self, expression);
    }

    fn visit_local(&mut self, local: &'ast Local) {
        if local
            .init
            .as_ref()
            .is_some_and(|initialization| initialization.diverge.is_some())
        {
            self.complexity += 1;
        }
        visit::visit_local(self, local);
    }

    fn visit_item_fn(&mut self, _function: &'ast ItemFn) {}

    fn visit_impl_item_fn(&mut self, _function: &'ast ImplItemFn) {}

    fn visit_trait_item_fn(&mut self, _function: &'ast TraitItemFn) {}

    fn visit_macro(&mut self, _mac: &'ast Macro) {}
}

fn type_name(ty: &Type) -> String {
    match ty {
        Type::Path(path) => path
            .path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect::<Vec<_>>()
            .join("::"),
        Type::Reference(reference) => type_name(&reference.elem),
        Type::Group(group) => type_name(&group.elem),
        Type::Paren(paren) => type_name(&paren.elem),
        _ => "<impl>".to_string(),
    }
}

fn assign_lines(source: &str, measurements: &mut [CollectedMeasurement]) {
    let declarations = declaration_lines(source);
    let mut declaration_index = 0;
    for measurement in measurements {
        if let Some((offset, (_, line))) = declarations[declaration_index..]
            .iter()
            .enumerate()
            .find(|(_, (name, _))| name == &measurement.source_name)
        {
            measurement.line = *line;
            declaration_index += offset + 1;
        }
    }
}

fn declaration_lines(source: &str) -> Vec<(String, usize)> {
    let mut declarations = Vec::new();
    for (index, line) in source.lines().enumerate() {
        let code = line.split_once("//").map_or(line, |(code, _)| code);
        let mut remainder = code;
        while let Some(position) = remainder.find("fn ") {
            let before = &remainder[..position];
            let follows_identifier = before
                .chars()
                .next_back()
                .is_some_and(|character| character == '_' || character.is_alphanumeric());
            let after = &remainder[position + 3..];
            let name = after
                .chars()
                .take_while(|character| {
                    *character == '#' || *character == '_' || character.is_alphanumeric()
                })
                .collect::<String>();
            if !follows_identifier && !name.is_empty() {
                declarations.push((name, index + 1));
            }
            remainder = after;
        }
    }
    declarations
}

#[cfg(test)]
#[path = "tests/complexity/mod.rs"]
mod tests;
