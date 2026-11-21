use super::{BenchmarkTarget, Runner};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
use syn::{
    parse::Parser,
    visit::{self, Visit},
};

pub(super) fn validate(
    root: &Path,
    target: &BenchmarkTarget,
    entry: &Path,
    package: &Path,
) -> Result<(), String> {
    let mut graph = Sources::default();
    graph
        .read(root, entry)
        .map_err(|error| format!("{}: {error}", target.id))?;
    if entry.extension().is_some_and(|extension| extension == "rs") {
        let entry_text = fs::read_to_string(entry)
            .map_err(|error| format!("{} source {}: {error}", target.id, entry.display()))?;
        if target
            .package
            .as_ref()
            .is_some_and(|name| entry_text.contains(&name.replace('-', "_")))
        {
            let manifest = package.join("Cargo.toml");
            let manifest: toml::Value =
                toml::from_str(&fs::read_to_string(&manifest).map_err(|error| {
                    format!(
                        "{} source manifest {}: {error}",
                        target.id,
                        manifest.display()
                    )
                })?)
                .map_err(|error| format!("{} source manifest: {error}", target.id))?;
            let library = package.join(
                manifest
                    .get("lib")
                    .and_then(|lib| lib.get("path"))
                    .and_then(toml::Value::as_str)
                    .unwrap_or("src/lib.rs"),
            );
            if library.is_file() {
                graph
                    .read(root, &library)
                    .map_err(|error| format!("{}: {error}", target.id))?;
            }
        }
    }
    let contract = &graph.contract;
    if !contract.errors.is_empty() {
        return Err(format!("{}: {}", target.id, contract.errors.join("; ")));
    }
    let fail = |message: &str| {
        Err(format!(
            "{}: source {} {message}",
            target.id,
            entry.display()
        ))
    };
    match target.runner {
        Runner::CargoCallgrind => {
            if !contract.entry || !contract.instructions {
                return fail("does not implement an instruction-count harness");
            }
            if !contract.criterion && !contract.measurements {
                return fail("has neither a Criterion entry nor a measurement workload");
            }
            if !contract.groups.is_empty() && target.cases.len() == 1 {
                let case = &target.cases[0];
                if !contract
                    .groups
                    .iter()
                    .any(|group| case == group || case.ends_with(&format!(".{group}")))
                {
                    return fail("does not name the registered Callgrind benchmark group");
                }
            }
        }
        Runner::CargoCounter => {
            if !contract.entry || !graph.counter_report {
                return fail("does not emit the JSON allocation-counter protocol");
            }
        }
        Runner::CargoExample => {
            if !contract.entry || !contract.measurements {
                return fail("does not expose a benchmark entry and measurement protocol");
            }
        }
        Runner::Command => {
            if !contract.measurements {
                return fail("does not emit the benchmark measurement protocol");
            }
        }
        _ => return Ok(()),
    }
    if matches!(
        target.runner,
        Runner::CargoExample | Runner::CargoCallgrind | Runner::Command
    ) && !contract.dynamic_cases
        && !contract.cases.is_empty()
    {
        for case in target
            .cases
            .iter()
            .chain(target.bounds.iter().map(|bound| &bound.case))
            .chain(target.required_outputs.iter().map(|output| &output.case))
        {
            if !contract.cases.contains(case) {
                return fail(&format!("does not declare registered case {case}"));
            }
        }
    }
    if matches!(target.runner, Runner::CargoExample | Runner::Command)
        && !contract.dynamic_metrics
        && !contract.metrics.is_empty()
    {
        for metric in std::iter::once(&target.metric)
            .chain(target.case_metrics.values())
            .chain(target.bounds.iter().map(|bound| &bound.metric))
            .chain(target.required_outputs.iter().map(|output| &output.metric))
        {
            if !contract.metrics.contains(metric.as_str()) {
                return fail(&format!("does not emit registered metric {metric:?}"));
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct Sources {
    visited: BTreeSet<PathBuf>,
    contract: Contract,
    counter_report: bool,
}

impl Sources {
    fn read(&mut self, root: &Path, path: &Path) -> Result<(), String> {
        let path = fs::canonicalize(path)
            .map_err(|error| format!("read benchmark source {}: {error}", path.display()))?;
        if !self.visited.insert(path.clone()) {
            return Ok(());
        }
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("read benchmark source {}: {error}", path.display()))?;
        self.counter_report |= text.contains("println!")
            && ["case", "size", "allocations", "allocated_bytes"]
                .iter()
                .all(|field| text.contains(field));
        if path.extension().is_none_or(|extension| extension != "rs") {
            self.contract.foreign_protocol(&text);
            return Ok(());
        }
        let file = syn::parse_file(&text)
            .map_err(|error| format!("parse benchmark source {}: {error}", path.display()))?;
        self.contract.visit_file(&file);
        let parent = path
            .parent()
            .ok_or_else(|| format!("benchmark source has no parent: {}", path.display()))?;
        let base = if matches!(
            path.file_name().and_then(|name| name.to_str()),
            Some("mod.rs" | "lib.rs" | "main.rs")
        ) {
            parent.to_path_buf()
        } else {
            parent.join(
                path.file_stem()
                    .ok_or_else(|| format!("benchmark source has no stem: {}", path.display()))?,
            )
        };
        let mut modules = Vec::new();
        modules_in(&file.items, parent, &base, &mut modules)?;
        for module in modules {
            self.read(root, &module)?;
        }
        // Drivers may forward the measurement protocol through an authored script.
        for literal in self.contract.files.clone() {
            for script in [root.join(&literal), parent.join(&literal)] {
                if script.is_file() {
                    self.read(root, &script)?;
                    break;
                }
            }
        }
        Ok(())
    }
}

fn modules_in(
    items: &[syn::Item],
    parent: &Path,
    base: &Path,
    paths: &mut Vec<PathBuf>,
) -> Result<(), String> {
    for item in items {
        if let syn::Item::Macro(item) = item
            && let Ok(file) = syn::parse2::<syn::File>(item.mac.tokens.clone())
        {
            modules_in(&file.items, parent, base, paths)?;
        }
        let syn::Item::Mod(module) = item else {
            continue;
        };
        if module.attrs.iter().any(|attribute| {
            attribute.path().is_ident("cfg")
                && matches!(&attribute.meta, syn::Meta::List(list) if list.tokens.to_string() == "test")
        }) {
            continue;
        }
        if let Some((_, items)) = &module.content {
            modules_in(items, parent, &base.join(module.ident.to_string()), paths)?;
            continue;
        }
        let explicit = module.attrs.iter().find_map(|attribute| {
            if !attribute.path().is_ident("path") {
                return None;
            }
            let syn::Meta::NameValue(value) = &attribute.meta else {
                return None;
            };
            literal(&value.value).map(|value| parent.join(value))
        });
        let sibling = base.join(format!("{}.rs", module.ident));
        let path = explicit.unwrap_or_else(|| {
            if sibling.is_file() {
                sibling
            } else {
                base.join(module.ident.to_string()).join("mod.rs")
            }
        });
        if !path.is_file() {
            return Err(format!(
                "benchmark source module is missing: {}",
                path.display()
            ));
        }
        paths.push(path);
    }
    Ok(())
}

#[derive(Default)]
struct Contract {
    entry: bool,
    criterion: bool,
    instructions: bool,
    measurements: bool,
    dynamic_cases: bool,
    dynamic_metrics: bool,
    cases: BTreeSet<String>,
    metrics: BTreeSet<String>,
    groups: BTreeSet<String>,
    files: BTreeSet<String>,
    errors: Vec<String>,
}

impl Contract {
    fn json_protocol(&mut self, node: &syn::Macro) {
        let parse = |input: syn::parse::ParseStream<'_>| {
            let body;
            syn::braced!(body in input);
            let mut fields = Vec::new();
            while !body.is_empty() {
                let key: syn::LitStr = body.parse()?;
                body.parse::<syn::Token![:]>()?;
                let value: syn::Expr = body.parse()?;
                fields.push((key.value(), value));
                if body.is_empty() {
                    break;
                }
                body.parse::<syn::Token![,]>()?;
            }
            Ok::<_, syn::Error>(fields)
        };
        let Ok(fields) = parse.parse2(node.tokens.clone()) else {
            return;
        };
        if !["case", "metric", "value"]
            .iter()
            .all(|key| fields.iter().any(|(name, _)| name == key))
        {
            return;
        }
        self.measurements = true;
        let mut names = BTreeSet::new();
        for (key, value) in fields {
            if !names.insert(key.clone()) {
                self.errors
                    .push(format!("duplicate JSON measurement field {key}"));
            }
            if !matches!(key.as_str(), "case" | "metric") {
                continue;
            }
            if let Some(value) = literal(&value) {
                match acacia_bench::registry::validate_id(&key, &value) {
                    Ok(()) if key == "case" => {
                        self.cases.insert(value);
                    }
                    Ok(()) => {
                        self.metrics.insert(value);
                    }
                    Err(error) => self.errors.push(error),
                }
            } else if key == "case" {
                self.dynamic_cases = true;
            } else {
                self.dynamic_metrics = true;
            }
        }
    }

    fn foreign_protocol(&mut self, text: &str) {
        if !(text.contains("JSON.stringify") || text.contains("json.dumps"))
            || !["case", "metric", "value"]
                .iter()
                .all(|field| text.contains(field))
            || !(text.contains("write") || text.contains("appendFileSync"))
        {
            return;
        }
        self.measurements = true;
        let (cases, dynamic_cases) = field_values(text, "case");
        self.cases.extend(cases);
        self.dynamic_cases |= dynamic_cases;
        let (metrics, dynamic_metrics) = field_values(text, "metric");
        self.metrics.extend(metrics);
        self.dynamic_metrics |= dynamic_metrics;
    }
}

fn field_values(text: &str, field: &str) -> (BTreeSet<String>, bool) {
    let mut literals = BTreeSet::new();
    let mut dynamic = false;
    for (offset, _) in text.match_indices(field) {
        let previous = text[..offset].chars().next_back();
        if previous.is_some_and(|character| character.is_alphanumeric() || character == '_') {
            continue;
        }
        let mut suffix = &text[offset + field.len()..];
        if let Some(quote @ ('\'' | '"')) = previous {
            let Some(rest) = suffix.strip_prefix(quote) else {
                continue;
            };
            suffix = rest;
        }
        let Some(value) = suffix.trim_start().strip_prefix(':') else {
            continue;
        };
        let value = value.trim_start();
        if let Some(quote @ ('\'' | '"')) = value.chars().next()
            && let Some((literal, _)) = value[1..].split_once(quote)
        {
            literals.insert(literal.to_owned());
        } else {
            dynamic = true;
        }
    }
    (literals, dynamic)
}

impl<'ast> Visit<'ast> for Contract {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.entry |= node.sig.ident == "main";
        visit::visit_item_fn(self, node);
    }
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        if let Some(name) = node.path.segments.last() {
            self.criterion |= name.ident == "criterion_main";
            self.entry |= name.ident == "criterion_main";
            self.instructions |= name.ident == "instruction_group";
            if name.ident == "json" {
                self.json_protocol(node);
            }
        }
        if let Ok(file) = syn::parse2::<syn::File>(node.tokens.clone()) {
            let mut nested = Contract::default();
            nested.visit_file(&file);
            self.entry |= nested.entry;
            self.criterion |= nested.criterion;
            self.instructions |= nested.instructions;
            self.measurements |= nested.measurements;
            self.dynamic_cases |= nested.dynamic_cases;
            self.dynamic_metrics |= nested.dynamic_metrics;
            self.cases.extend(nested.cases);
            self.metrics.extend(nested.metrics);
            self.groups.extend(nested.groups);
            self.files.extend(nested.files);
            self.errors.extend(nested.errors);
        }
        visit::visit_macro(self, node);
    }
    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if node.method == "start"
            && matches!(node.receiver.as_ref(), syn::Expr::Path(path) if path.path.segments.last().is_some_and(|segment| segment.ident == "Instructions"))
        {
            self.instructions = true;
        }
        if node.method == "benchmark_group"
            && let Some(group) = node.args.first().and_then(literal)
        {
            self.groups.insert(group);
        }
        visit::visit_expr_method_call(self, node);
    }
    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let syn::Expr::Path(path) = node.func.as_ref()
            && let Some(name) = path.path.segments.last()
        {
            if name.ident == "set_case" {
                if let Some(case) = node.args.first().and_then(literal) {
                    self.cases.insert(case);
                } else {
                    self.dynamic_cases = true;
                }
            }
            if name.ident == "record_measurement" {
                self.measurements = true;
                if let Some(metric) = node.args.first().and_then(literal) {
                    match acacia_bench::registry::validate_id("metric", &metric) {
                        Ok(()) => {
                            self.metrics.insert(metric);
                        }
                        Err(error) => self
                            .errors
                            .push(format!("invalid measurement metric {metric}: {error}")),
                    }
                } else {
                    self.dynamic_metrics = true;
                }
            }
        }
        visit::visit_expr_call(self, node);
    }
    fn visit_lit_str(&mut self, node: &'ast syn::LitStr) {
        let value = node.value();
        if [".ts", ".py", ".cs"]
            .iter()
            .any(|suffix| value.ends_with(suffix))
        {
            self.files.insert(value);
        }
        visit::visit_lit_str(self, node);
    }
}

fn literal(expression: &syn::Expr) -> Option<String> {
    let syn::Expr::Lit(expression) = expression else {
        return None;
    };
    let syn::Lit::Str(value) = &expression.lit else {
        return None;
    };
    Some(value.value())
}

#[cfg(test)]
#[path = "../../tests/bench/registry/source.rs"]
mod tests;
