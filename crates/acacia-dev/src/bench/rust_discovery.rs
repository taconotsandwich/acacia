use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use syn::{
    bracketed, parenthesized,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
    visit::{self, Visit},
    Expr, ExprCall, ExprMethodCall, Lit, LitStr, Macro, Token,
};

const CASE_MACRO: &str = "criterion_case";
const PARAMETERIZED_MACRO: &str = "criterion_parameterized_cases";
const PARAMETERIZED_SETUP_MACRO: &str = "criterion_parameterized_cases_with_setup";

pub(super) fn validate_rust_source(
    path: &Path,
    expected_cases: &[String],
    expected_samples: &[String],
) -> Result<(), String> {
    let source = fs::read_to_string(path)
        .map_err(|err| format!("read benchmark source {}: {err}", path.display()))?;
    let discovered = discover_cases(&source)
        .map_err(|err| format!("validate benchmark source {}: {err}", path.display()))?;
    let expected_cases = expected_cases.iter().cloned().collect::<BTreeSet<_>>();
    if discovered != expected_cases {
        return Err(format!(
            "benchmark cases do not match registry for {}: registered={expected_cases:?}, discovered={discovered:?}",
            path.display()
        ));
    }
    let contract = discover_sample_contract(&source)
        .map_err(|err| format!("validate benchmark source {}: {err}", path.display()))?;
    if contract.required != expected_samples {
        return Err(format!(
            "benchmark required samples do not match registry for {}: registered={expected_samples:?}, discovered={:?}",
            path.display(), contract.required
        ));
    }
    let expected_consumed = expected_samples.iter().cloned().collect::<BTreeSet<_>>();
    if contract.consumed != expected_consumed {
        return Err(format!(
            "benchmark consumed samples do not match registry for {}: registered={expected_consumed:?}, discovered={:?}",
            path.display(), contract.consumed
        ));
    }
    Ok(())
}

pub(super) fn validate_rust_discovery(
    root: &Path,
    registered: &BTreeSet<PathBuf>,
) -> Result<(), String> {
    let crates = root.join("crates");
    for entry in fs::read_dir(&crates)
        .map_err(|err| format!("read benchmark crate directory {}: {err}", crates.display()))?
    {
        let benches = entry
            .map_err(|err| format!("read benchmark crate entry: {err}"))?
            .path()
            .join("benches");
        let Ok(sources) = fs::read_dir(&benches) else {
            continue;
        };
        for source in sources {
            let path = source
                .map_err(|err| format!("read benchmark source entry: {err}"))?
                .path();
            if path.extension().and_then(|value| value.to_str()) != Some("rs") {
                continue;
            }
            let text = fs::read_to_string(&path)
                .map_err(|err| format!("read benchmark source {}: {err}", path.display()))?;
            if text.contains("criterion_group!") && !registered.contains(&path) {
                return Err(format!(
                    "Criterion benchmark is not registered in benchmarks.toml: {}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

fn discover_cases(source: &str) -> Result<BTreeSet<String>, String> {
    let file = syn::parse_file(source).map_err(|err| format!("parse Rust source: {err}"))?;
    let mut visitor = CaseVisitor::default();
    visitor.visit_file(&file);
    if !visitor.errors.is_empty() {
        return Err(visitor.errors.join("; "));
    }
    Ok(visitor.cases)
}

fn discover_sample_contract(source: &str) -> Result<SampleContract, String> {
    let file = syn::parse_file(source).map_err(|err| format!("parse Rust source: {err}"))?;
    let mut visitor = SampleContractVisitor::default();
    visitor.visit_file(&file);
    if !visitor.errors.is_empty() {
        return Err(visitor.errors.join("; "));
    }
    let required = visitor.required.into_iter().next().ok_or_else(|| {
        "benchmark source must call BenchmarkSamples::require exactly once".to_string()
    })?;
    Ok(SampleContract {
        required,
        consumed: visitor.consumed,
    })
}

struct SampleContract {
    required: Vec<String>,
    consumed: BTreeSet<String>,
}

#[derive(Default)]
struct SampleContractVisitor {
    required: Vec<Vec<String>>,
    consumed: BTreeSet<String>,
    errors: Vec<String>,
}

impl<'ast> Visit<'ast> for SampleContractVisitor {
    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        if is_benchmark_samples_call(&node.func, "require") {
            match parse_required_samples(node) {
                Ok(samples) if self.required.is_empty() => self.required.push(samples),
                Ok(_) => self.errors.push(
                    "benchmark source must call BenchmarkSamples::require exactly once".to_string(),
                ),
                Err(err) => self.errors.push(err),
            }
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        if node.method == "workload_seed" {
            match parse_one_literal(&node.args, "workload_seed") {
                Ok(sample) if self.consumed.insert(sample.clone()) => {}
                Ok(sample) => self.errors.push(format!(
                    "benchmark consumes sample '{sample}' more than once"
                )),
                Err(err) => self.errors.push(err),
            }
        }
        visit::visit_expr_method_call(self, node);
    }
}

fn is_benchmark_samples_call(function: &Expr, method: &str) -> bool {
    let Expr::Path(path) = function else {
        return false;
    };
    let mut segments = path.path.segments.iter().rev();
    segments
        .next()
        .is_some_and(|segment| segment.ident == method)
        && segments
            .next()
            .is_some_and(|segment| segment.ident == "BenchmarkSamples")
}

fn parse_required_samples(call: &ExprCall) -> Result<Vec<String>, String> {
    if call.args.len() != 1 {
        return Err("BenchmarkSamples::require must receive one literal sample array".to_string());
    }
    let Expr::Reference(reference) = &call.args[0] else {
        return Err("BenchmarkSamples::require must receive a borrowed literal array".to_string());
    };
    let Expr::Array(array) = reference.expr.as_ref() else {
        return Err("BenchmarkSamples::require must receive a borrowed literal array".to_string());
    };
    if array.elems.is_empty() {
        return Err("BenchmarkSamples::require sample array cannot be empty".to_string());
    }
    array
        .elems
        .iter()
        .map(|value| parse_literal(value, "BenchmarkSamples::require"))
        .collect()
}

fn parse_one_literal(
    arguments: &Punctuated<Expr, Token![,]>,
    method: &str,
) -> Result<String, String> {
    if arguments.len() != 1 {
        return Err(format!("{method} must receive one literal sample id"));
    }
    parse_literal(&arguments[0], method)
}

fn parse_literal(value: &Expr, method: &str) -> Result<String, String> {
    let Expr::Lit(literal) = value else {
        return Err(format!("{method} sample id must be a string literal"));
    };
    let Lit::Str(value) = &literal.lit else {
        return Err(format!("{method} sample id must be a string literal"));
    };
    Ok(value.value())
}

#[derive(Default)]
struct CaseVisitor {
    cases: BTreeSet<String>,
    errors: Vec<String>,
}

impl CaseVisitor {
    fn insert(&mut self, id: String) {
        if !self.cases.insert(id.clone()) {
            self.errors
                .push(format!("benchmark case '{id}' is declared more than once"));
        }
    }

    fn reject_direct_registrations(&mut self, expressions: &[Expr]) {
        let mut visitor = DirectRegistrationVisitor::default();
        for expression in expressions {
            visitor.visit_expr(expression);
        }
        self.errors.extend(visitor.errors);
    }
}

impl<'ast> Visit<'ast> for CaseVisitor {
    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        if is_registration_method(&node.method.to_string()) {
            self.errors.push(format!(
                "direct Criterion registration '{}' bypasses the benchmark case contract",
                node.method
            ));
        }
        visit::visit_expr_method_call(self, node);
    }

    fn visit_macro(&mut self, node: &'ast Macro) {
        let Some(name) = node
            .path
            .segments
            .last()
            .map(|segment| segment.ident.to_string())
        else {
            return;
        };
        match name.as_str() {
            CASE_MACRO => match syn::parse2::<SingleCase>(node.tokens.clone()) {
                Ok(case) => {
                    self.insert(case.id.value());
                    self.reject_direct_registrations(&case.expressions);
                }
                Err(err) => self
                    .errors
                    .push(format!("invalid {CASE_MACRO} invocation: {err}")),
            },
            PARAMETERIZED_MACRO | PARAMETERIZED_SETUP_MACRO => {
                match syn::parse2::<ParameterizedCases>(node.tokens.clone()) {
                    Ok(cases) => {
                        let expected_callbacks = usize::from(name == PARAMETERIZED_SETUP_MACRO) + 1;
                        if cases.callbacks.len() != expected_callbacks {
                            self.errors.push(format!(
                                "{name} requires {expected_callbacks} callback expression(s)"
                            ));
                        }
                        for case in cases.cases {
                            self.insert(case.id.value());
                            self.reject_direct_registrations(&[case.parameter]);
                        }
                        self.reject_direct_registrations(&cases.callbacks);
                    }
                    Err(err) => self
                        .errors
                        .push(format!("invalid {name} invocation: {err}")),
                }
            }
            _ => visit::visit_macro(self, node),
        }
    }
}

#[derive(Default)]
struct DirectRegistrationVisitor {
    errors: Vec<String>,
}

impl<'ast> Visit<'ast> for DirectRegistrationVisitor {
    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        if is_registration_method(&node.method.to_string()) {
            self.errors.push(format!(
                "direct Criterion registration '{}' inside a case declaration is not allowed",
                node.method
            ));
        }
        visit::visit_expr_method_call(self, node);
    }
}

fn is_registration_method(method: &str) -> bool {
    matches!(method, "bench_function" | "bench_with_input")
}

struct SingleCase {
    id: LitStr,
    expressions: Vec<Expr>,
}

impl Parse for SingleCase {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let group = input.parse()?;
        input.parse::<Token![,]>()?;
        let id = input.parse()?;
        input.parse::<Token![,]>()?;
        let routine = input.parse()?;
        if input.peek(Token![,]) {
            input.parse::<Token![,]>()?;
        }
        if !input.is_empty() {
            return Err(input.error("unexpected criterion_case arguments"));
        }
        Ok(Self {
            id,
            expressions: vec![group, routine],
        })
    }
}

struct ParameterizedCase {
    id: LitStr,
    parameter: Expr,
}

impl Parse for ParameterizedCase {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let content;
        parenthesized!(content in input);
        let id = content.parse()?;
        content.parse::<Token![,]>()?;
        let parameter = content.parse()?;
        if content.peek(Token![,]) {
            content.parse::<Token![,]>()?;
        }
        if !content.is_empty() {
            return Err(content.error("unexpected parameterized case fields"));
        }
        Ok(Self { id, parameter })
    }
}

struct ParameterizedCases {
    cases: Vec<ParameterizedCase>,
    callbacks: Vec<Expr>,
}

impl Parse for ParameterizedCases {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let _group: Expr = input.parse()?;
        input.parse::<Token![,]>()?;
        let content;
        bracketed!(content in input);
        let cases = Punctuated::<ParameterizedCase, Token![,]>::parse_terminated(&content)?;
        if cases.is_empty() {
            return Err(content.error("parameterized benchmark cases cannot be empty"));
        }
        input.parse::<Token![,]>()?;
        let callbacks = Punctuated::<Expr, Token![,]>::parse_terminated(input)?;
        Ok(Self {
            cases: cases.into_iter().collect(),
            callbacks: callbacks.into_iter().collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_single_and_parameterized_cases() {
        let source = r#"
            fn bench(group: &mut Group) {
                acacia_benchmark_support::criterion_case!(
                    group,
                    "core.single",
                    |b| b.iter(|| run()),
                );
                acacia_benchmark_support::criterion_parameterized_cases!(
                    group,
                    [("core.small", 1usize), ("core.large", 100usize)],
                    |b, value| b.iter(|| run_with(value)),
                );
            }
        "#;
        assert_eq!(
            discover_cases(source).unwrap(),
            BTreeSet::from([
                "core.large".to_string(),
                "core.single".to_string(),
                "core.small".to_string(),
            ])
        );
    }

    #[test]
    fn rejects_direct_or_duplicate_registration() {
        let direct = "fn bench(group: &mut Group) { group.bench_function(\"core.case\", run); }";
        assert!(discover_cases(direct).unwrap_err().contains("bypasses"));

        let duplicate = r#"
            fn bench(group: &mut Group) {
                acacia_benchmark_support::criterion_case!(group, "core.case", run);
                acacia_benchmark_support::criterion_case!(group, "core.case", run);
            }
        "#;
        assert!(discover_cases(duplicate)
            .unwrap_err()
            .contains("more than once"));
    }

    #[test]
    fn discovers_exact_required_and_consumed_samples() {
        let source = r#"
            fn bench() {
                let samples = BenchmarkSamples::require(&["2d-minimal", "3d-minimal"])
                    .unwrap();
                let seed_2d = samples.workload_seed("2d-minimal").unwrap();
                let seed_3d = samples.workload_seed("3d-minimal").unwrap();
                run(seed_2d, seed_3d);
            }
        "#;
        let contract = discover_sample_contract(source).unwrap();
        assert_eq!(contract.required, ["2d-minimal", "3d-minimal"]);
        assert_eq!(
            contract.consumed,
            BTreeSet::from(["2d-minimal".to_string(), "3d-minimal".to_string()])
        );
    }
}
