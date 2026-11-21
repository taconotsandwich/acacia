use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use syn::{
    Attribute, Expr, ExprPath, Item, ItemFn, Macro, Token,
    parse::Parser,
    punctuated::Punctuated,
    visit::{self, Visit},
};

mod api_boundary;
mod child_stdio;
mod file_walk;
#[path = "ledger.rs"]
mod ledger;
mod source_inputs;
mod synthetic_sources;
#[path = "test_inventory.rs"]
mod test_inventory;

use {
    file_walk::workspace_files, ledger::LEGACY_SOURCE_TEXT_TESTS, test_inventory::DeclaredModules,
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct FunctionId {
    scope: String,
    module: Vec<String>,
    name: String,
}

#[derive(Clone, Debug)]
struct FunctionFacts {
    id: FunctionId,
    test_call_site: Option<String>,
    source_path: PathBuf,
    includes_source_text: bool,
    included_files: Vec<PathBuf>,
    references: Vec<CallPath>,
}

struct ParsedSource {
    path: PathBuf,
    syntax: syn::File,
}

#[derive(Clone, Debug)]
struct CallPath {
    segments: Vec<String>,
}

#[derive(Default)]
struct BodyVisitor {
    includes_source_text: bool,
    included_files: Vec<PathBuf>,
    references: Vec<CallPath>,
}

impl<'ast> Visit<'ast> for BodyVisitor {
    fn visit_expr_path(&mut self, node: &'ast ExprPath) {
        self.references.push(CallPath {
            segments: node
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect(),
        });
        visit::visit_expr_path(self, node);
    }

    fn visit_macro(&mut self, node: &'ast Macro) {
        if node.path.is_ident("include_str") {
            match syn::parse2::<syn::LitStr>(node.tokens.clone()) {
                Ok(path) => self.included_files.push(PathBuf::from(path.value())),
                Err(_) => self.includes_source_text = true,
            }
            return;
        }
        let parser = Punctuated::<Expr, Token![,]>::parse_terminated;
        match parser.parse2(node.tokens.clone()) {
            Ok(expressions) => {
                for expression in &expressions {
                    self.visit_expr(expression);
                }
            }
            _ => {
                if node.tokens.to_string().contains("include_str !") {
                    self.includes_source_text = true;
                }
            }
        }
        visit::visit_path(self, &node.path);
    }
}

#[derive(Debug, Eq, PartialEq)]
struct RatchetViolation {
    path: String,
    test: String,
}

#[test]
fn repository_source_text_test_call_sites_do_not_grow() {
    let root = acacia_dev_support::workspace_root().expect("find workspace root");
    let actual = repository_inventory(&root).expect("inventory source-text tests");
    let violations = ratchet_violations(&actual);

    assert!(
        violations.is_empty(),
        "source-text test call sites grew; replace each new source inspection with an executed \
         behavior contract, or correct the frozen ledger only when establishing a reviewed \
         baseline:\n{}",
        violations
            .iter()
            .map(|violation| format!("{}::{}", violation.path, violation.test))
            .collect::<Vec<_>>()
            .join("\n")
    );
    println!(
        "source-text ratchet: {} of {} legacy call sites remain",
        actual.len(),
        LEGACY_SOURCE_TEXT_TESTS.len(),
    );
    ledger::assert_no_stale_entries(&actual);
}

#[test]
fn legacy_call_site_ledger_is_sorted_and_unique() {
    for pair in LEGACY_SOURCE_TEXT_TESTS.windows(2) {
        assert!(
            pair[0] < pair[1],
            "{}::{} must sort before {}::{}",
            pair[0].0,
            pair[0].1,
            pair[1].0,
            pair[1].1,
        );
    }
}

fn repository_inventory(root: &Path) -> Result<Vec<(String, String)>, String> {
    let sources = repository_sources(root)?;
    let files = workspace_files(root, [])?;
    let modules = repository_modules(root)?;
    source_inputs::inventory(&sources, &files, &modules)
}

// Where the workspace's crate roots declare each file they reach.
fn repository_modules(root: &Path) -> Result<DeclaredModules, String> {
    let roots = acacia_dev_catalog::source_modules::workspace_roots(root)?;
    test_inventory::declared_modules(&roots, |path| std::fs::read_to_string(root.join(path)).ok())
}

// Where the conventional crate roots among synthetic sources declare each
// file they reach.
fn owned_modules(sources: &[(PathBuf, String)]) -> Result<DeclaredModules, String> {
    let roots = test_inventory::conventional_roots(sources.iter().map(|(path, _)| path.as_path()));
    test_inventory::declared_modules(&roots, |path| {
        sources
            .iter()
            .find(|(source, _)| source == path)
            .map(|(_, text)| text.clone())
    })
}

fn repository_sources(root: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    workspace_files(root, ["*.rs"])?
        .into_iter()
        .map(|relative| {
            let path = root.join(&relative);
            let source = std::fs::read_to_string(&path)
                .map_err(|error| format!("read {}: {error}", path.display()))?;
            Ok((relative, source))
        })
        .collect()
}

fn inventory_from_sources(sources: &[(&str, &str)]) -> Result<Vec<(String, String)>, String> {
    let owned = sources
        .iter()
        .map(|(path, source)| (PathBuf::from(path), (*source).to_string()))
        .collect::<Vec<_>>();
    inventory_from_owned_sources(&owned)
}

fn inventory_from_owned_sources(
    sources: &[(PathBuf, String)],
) -> Result<Vec<(String, String)>, String> {
    let modules = owned_modules(sources)?;
    let files = sources
        .iter()
        .map(|(path, _)| path.clone())
        .collect::<Vec<_>>();
    source_inputs::inventory(sources, &files, &modules)
}

// Call and import identities include their source scope. Keep that scope's
// syntax alive for analysis, then release it before parsing the next one.
fn for_each_source_scope(
    sources: &[(PathBuf, String)],
    mut visit: impl FnMut(&[ParsedSource], &[String]),
) -> Result<(), String> {
    let mut scopes = BTreeMap::<String, Vec<_>>::new();
    for source in sources {
        scopes
            .entry(source_scope(&source.0).0)
            .or_default()
            .push(source);
    }
    for scope in scopes.into_values() {
        let parsed = scope
            .iter()
            .map(|(path, source)| {
                let syntax = syn::parse_file(source)
                    .map_err(|error| format!("parse {}: {error}", path.display()))?;
                Ok(ParsedSource {
                    path: path.clone(),
                    syntax,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let texts = scope
            .into_iter()
            .map(|(_, text)| text.clone())
            .collect::<Vec<_>>();
        visit(&parsed, &texts);
    }
    Ok(())
}

// A file sits in the module its declaration establishes, not the one its directory spells: a
// `#[path]` redirect or an `include!` splice moves it. Deriving the module from the directory
// instead both misnames the test and cuts call resolution to helpers in the declaring module.
fn functions_with_declared_modules(
    sources: &[ParsedSource],
    overrides: &DeclaredModules,
) -> Vec<FunctionFacts> {
    let mut functions = Vec::new();
    for source in sources {
        let (scope, default_module) = source_scope(&source.path);
        for module in test_inventory::source_modules(&source.path, &default_module, overrides) {
            collect_functions(
                &source.path,
                &scope,
                &module,
                &source.syntax.items,
                &mut functions,
            );
        }
    }
    functions
}

fn source_text_inventory(functions: &[FunctionFacts]) -> Vec<(String, String)> {
    let index = function_index(functions);
    let mut inventory = BTreeSet::new();
    for function in functions {
        let Some(call_site) = function.test_call_site.as_ref() else {
            continue;
        };
        if reaches_source_text(&function.id, &index, functions, &mut BTreeSet::new())
            && let Some(test) = split_test_call_site(call_site)
        {
            inventory.insert(test);
        }
    }
    inventory.into_iter().collect()
}

fn split_test_call_site(call_site: &str) -> Option<(String, String)> {
    let (path, test) = call_site.split_once("::")?;
    Some((path.to_string(), test.to_string()))
}

fn collect_functions(
    path: &Path,
    scope: &str,
    module: &[String],
    items: &[Item],
    output: &mut Vec<FunctionFacts>,
) {
    for item in items {
        match item {
            Item::Fn(function) => {
                output.push(function_facts(path, scope, module, function));
            }
            Item::Const(item_const) => {
                output.push(expression_facts(
                    path,
                    scope,
                    module,
                    item_const.ident.to_string(),
                    item_const.expr.as_ref(),
                ));
            }
            Item::Static(item_static) => {
                output.push(expression_facts(
                    path,
                    scope,
                    module,
                    item_static.ident.to_string(),
                    item_static.expr.as_ref(),
                ));
            }
            Item::Mod(item_mod) => {
                let Some((_, items)) = &item_mod.content else {
                    continue;
                };
                let mut nested = module.to_vec();
                nested.push(item_mod.ident.to_string());
                collect_functions(path, scope, &nested, items, output);
            }
            _ => {}
        }
    }
}

fn function_facts(path: &Path, scope: &str, module: &[String], function: &ItemFn) -> FunctionFacts {
    let name = function.sig.ident.to_string();
    let mut visitor = BodyVisitor::default();
    visitor.visit_block(&function.block);
    let test_call_site = has_test_attribute(&function.attrs).then(|| {
        let mut qualified = module.to_vec();
        qualified.push(name.clone());
        format!("{}::{}", path.display(), qualified.join("::"))
    });
    FunctionFacts {
        id: FunctionId {
            scope: scope.to_string(),
            module: module.to_vec(),
            name,
        },
        test_call_site,
        source_path: path.to_path_buf(),
        included_files: visitor.included_files,
        includes_source_text: visitor.includes_source_text,
        references: visitor.references,
    }
}

fn expression_facts(
    path: &Path,
    scope: &str,
    module: &[String],
    name: String,
    expression: &Expr,
) -> FunctionFacts {
    let mut visitor = BodyVisitor::default();
    visitor.visit_expr(expression);
    FunctionFacts {
        id: FunctionId {
            scope: scope.to_string(),
            module: module.to_vec(),
            name,
        },
        test_call_site: None,
        source_path: path.to_path_buf(),
        included_files: visitor.included_files,
        includes_source_text: visitor.includes_source_text,
        references: visitor.references,
    }
}

fn has_test_attribute(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        attribute
            .path()
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "test")
    })
}

fn function_index(functions: &[FunctionFacts]) -> BTreeMap<FunctionId, usize> {
    functions
        .iter()
        .enumerate()
        .map(|(index, function)| (function.id.clone(), index))
        .collect()
}

fn reaches_source_text(
    id: &FunctionId,
    index: &BTreeMap<FunctionId, usize>,
    functions: &[FunctionFacts],
    visiting: &mut BTreeSet<FunctionId>,
) -> bool {
    if !visiting.insert(id.clone()) {
        return false;
    }
    let Some(function) = index.get(id).and_then(|index| functions.get(*index)) else {
        return false;
    };
    if function.includes_source_text {
        return true;
    }
    function.references.iter().any(|reference| {
        resolve_call(id, reference, index)
            .is_some_and(|called| reaches_source_text(&called, index, functions, visiting))
    })
}

fn resolve_call(
    caller: &FunctionId,
    call: &CallPath,
    index: &BTreeMap<FunctionId, usize>,
) -> Option<FunctionId> {
    let (name, prefix) = call.segments.split_last()?;
    let mut module = caller.module.clone();
    if let Some(first) = prefix.first() {
        match first.as_str() {
            "crate" => {
                module.clear();
                module.extend(prefix.iter().skip(1).cloned());
            }
            "self" => {
                module.extend(prefix.iter().skip(1).cloned());
            }
            "super" => {
                let mut supers = 0;
                while prefix.get(supers).is_some_and(|part| part == "super") {
                    supers += 1;
                }
                for _ in 0..supers {
                    module.pop();
                }
                module.extend(prefix.iter().skip(supers).cloned());
            }
            _ => module.extend(prefix.iter().cloned()),
        }
    }

    loop {
        let candidate = FunctionId {
            scope: caller.scope.clone(),
            module: module.clone(),
            name: name.clone(),
        };
        if index.contains_key(&candidate) {
            return Some(candidate);
        }
        if !prefix.is_empty() || module.pop().is_none() {
            break;
        }
    }
    None
}

fn source_scope(path: &Path) -> (String, Vec<String>) {
    let components = path
        .iter()
        .map(|component| component.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    if let Some(source_index) = components.iter().position(|part| part == "src") {
        let scope = components[..source_index].join("/");
        return (
            scope,
            module_from_relative(&components[source_index + 1..], true),
        );
    }
    if let Some(test_index) = components.iter().position(|part| part == "tests") {
        let mut scope = components[..test_index].join("/");
        scope.push_str("/tests");
        return (
            scope,
            module_from_relative(&components[test_index + 1..], false),
        );
    }
    (
        path.parent()
            .unwrap_or_else(|| Path::new(""))
            .display()
            .to_string(),
        module_from_relative(&components, false),
    )
}

fn module_from_relative(relative: &[String], source_root: bool) -> Vec<String> {
    let Some((file, directories)) = relative.split_last() else {
        return Vec::new();
    };
    let stem = Path::new(file)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(file);
    let mut module = directories.to_vec();
    let is_root = source_root && matches!(stem, "lib" | "main");
    if stem != "mod" && !is_root {
        module.push(stem.to_string());
    }
    module
}

fn ratchet_violations(actual: &[(String, String)]) -> Vec<RatchetViolation> {
    violations_against(LEGACY_SOURCE_TEXT_TESTS, actual)
}

fn violations_against<P, T>(baseline: &[(&str, &str)], actual: &[(P, T)]) -> Vec<RatchetViolation>
where
    P: AsRef<str>,
    T: AsRef<str>,
{
    let baseline = baseline.iter().copied().collect::<BTreeSet<_>>();
    actual
        .iter()
        .filter_map(|(path, test)| {
            let path = path.as_ref();
            let test = test.as_ref();
            (!baseline.contains(&(path, test))).then(|| RatchetViolation {
                path: path.to_owned(),
                test: test.to_owned(),
            })
        })
        .collect()
}
