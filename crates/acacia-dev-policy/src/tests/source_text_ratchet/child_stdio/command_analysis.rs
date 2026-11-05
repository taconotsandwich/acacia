use std::collections::{BTreeMap, BTreeSet};

use syn::{
    visit::Visit, Block, Expr, ExprAssign, ExprMethodCall, Item, ItemFn, ItemUse, Local, Pat,
    UseTree,
};

#[derive(Clone, Copy, Default)]
struct CommandState {
    stdin: bool,
    stdout: bool,
    stderr: bool,
}

pub(super) struct PendingViolation {
    pub(super) terminal: &'static str,
    pub(super) terminal_index: usize,
    pub(super) method_index: usize,
    pub(super) missing: Vec<&'static str>,
}

#[derive(Clone, Default, Eq, PartialEq)]
pub(super) struct ImportFacts {
    command_names: BTreeSet<String>,
    process_names: BTreeSet<String>,
    env_names: BTreeSet<String>,
    current_exe_names: BTreeSet<String>,
}

struct FunctionAnalyzer {
    imports: ImportFacts,
    current_exe_paths: BTreeSet<String>,
    commands: BTreeMap<String, CommandState>,
    terminal_count: usize,
    spawn_count: usize,
    status_count: usize,
    violations: Vec<PendingViolation>,
}

pub(super) fn analyze_function(function: &ItemFn, imports: &ImportFacts) -> Vec<PendingViolation> {
    let mut analyzer = FunctionAnalyzer::new(imports.clone());
    analyzer.visit_block(&function.block);
    analyzer.violations
}

impl FunctionAnalyzer {
    fn new(imports: ImportFacts) -> Self {
        Self {
            imports,
            current_exe_paths: BTreeSet::new(),
            commands: BTreeMap::new(),
            terminal_count: 0,
            spawn_count: 0,
            status_count: 0,
            violations: Vec::new(),
        }
    }

    fn note_terminal(&mut self, node: &ExprMethodCall, terminal: &'static str) {
        let terminal_index = self.terminal_count;
        self.terminal_count += 1;
        let method_index = match terminal {
            "spawn" => {
                let index = self.spawn_count;
                self.spawn_count += 1;
                index
            }
            "status" => {
                let index = self.status_count;
                self.status_count += 1;
                index
            }
            _ => return,
        };
        let Some(state) = command_state(
            &node.receiver,
            &self.imports,
            &self.current_exe_paths,
            &self.commands,
        ) else {
            return;
        };
        let missing = missing_streams(state);
        if !missing.is_empty() {
            self.violations.push(PendingViolation {
                terminal,
                terminal_index,
                method_index,
                missing,
            });
        }
    }

    fn record_binding(&mut self, name: String, expression: &Expr) {
        if current_exe_derived(expression, &self.imports, &self.current_exe_paths) {
            self.current_exe_paths.insert(name.clone());
        } else {
            self.current_exe_paths.remove(&name);
        }
        if let Some(state) = command_state(
            expression,
            &self.imports,
            &self.current_exe_paths,
            &self.commands,
        ) {
            self.commands.insert(name, state);
        } else {
            self.commands.remove(&name);
        }
    }
}

impl<'ast> Visit<'ast> for FunctionAnalyzer {
    fn visit_block(&mut self, node: &'ast Block) {
        let saved_imports = self.imports.clone();
        let saved_paths = self.current_exe_paths.clone();
        let saved_commands = self.commands.clone();
        for statement in &node.stmts {
            self.visit_stmt(statement);
        }
        self.imports = saved_imports;
        self.current_exe_paths = saved_paths;
        self.commands = saved_commands;
    }

    fn visit_item_fn(&mut self, _node: &'ast ItemFn) {}

    fn visit_item_use(&mut self, node: &'ast ItemUse) {
        let parent = self.imports.clone();
        self.imports.add_use(&node.tree, &parent);
    }

    fn visit_local(&mut self, node: &'ast Local) {
        if let Some(initializer) = &node.init {
            self.visit_expr(&initializer.expr);
            if let Some(name) = pattern_name(&node.pat) {
                self.record_binding(name, &initializer.expr);
            }
            if let Some((_, diverge)) = &initializer.diverge {
                self.visit_expr(diverge);
            }
        }
    }

    fn visit_expr_assign(&mut self, node: &'ast ExprAssign) {
        self.visit_expr(&node.right);
        if let Some(name) = expression_name(&node.left) {
            self.record_binding(name, &node.right);
        }
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        self.visit_expr(&node.receiver);
        for argument in &node.args {
            self.visit_expr(argument);
        }
        let method = node.method.to_string();
        if let Some(terminal) = terminal_name(&method) {
            self.note_terminal(node, terminal);
            return;
        }
        let Some(name) = root_command_name(&node.receiver) else {
            return;
        };
        if let Some(state) = command_state(
            &Expr::MethodCall(node.clone()),
            &self.imports,
            &self.current_exe_paths,
            &self.commands,
        ) {
            self.commands.insert(name, state);
        }
    }
}

impl ImportFacts {
    pub(super) fn from_items(items: &[Item], parent: &Self) -> Self {
        let mut imports = Self::default();
        for item in items {
            if let Item::Use(item_use) = item {
                imports.add_use(&item_use.tree, parent);
            }
        }
        imports
    }

    pub(super) fn merge(&mut self, other: &Self) -> bool {
        let previous = self.clone();
        self.extend(other);
        *self != previous
    }

    fn add_use(&mut self, tree: &UseTree, parent: &Self) {
        collect_use_tree(tree, &mut Vec::new(), self, parent);
    }

    fn extend(&mut self, other: &Self) {
        self.command_names
            .extend(other.command_names.iter().cloned());
        self.process_names
            .extend(other.process_names.iter().cloned());
        self.env_names.extend(other.env_names.iter().cloned());
        self.current_exe_names
            .extend(other.current_exe_names.iter().cloned());
    }

    fn register(&mut self, path: &[String], local: &str, parent: &Self) {
        match path {
            [std, process, command]
                if std == "std" && process == "process" && command == "Command" =>
            {
                self.command_names.insert(local.to_string());
            }
            [std, process] if std == "std" && process == "process" => {
                self.process_names.insert(local.to_string());
            }
            [std, env] if std == "std" && env == "env" => {
                self.env_names.insert(local.to_string());
            }
            [std, env, current] if std == "std" && env == "env" && current == "current_exe" => {
                self.current_exe_names.insert(local.to_string());
            }
            [super_name, name] if super_name == "super" => {
                if parent.command_names.contains(name) {
                    self.command_names.insert(local.to_string());
                }
                if parent.process_names.contains(name) {
                    self.process_names.insert(local.to_string());
                }
                if parent.env_names.contains(name) {
                    self.env_names.insert(local.to_string());
                }
                if parent.current_exe_names.contains(name) {
                    self.current_exe_names.insert(local.to_string());
                }
            }
            _ => {}
        }
    }
}

fn collect_use_tree(
    tree: &UseTree,
    prefix: &mut Vec<String>,
    imports: &mut ImportFacts,
    parent: &ImportFacts,
) {
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            collect_use_tree(&path.tree, prefix, imports, parent);
            prefix.pop();
        }
        UseTree::Name(name) if name.ident == "self" => {
            if let Some(local) = prefix.last() {
                imports.register(prefix, local, parent);
            }
        }
        UseTree::Name(name) => {
            prefix.push(name.ident.to_string());
            imports.register(prefix, &name.ident.to_string(), parent);
            prefix.pop();
        }
        UseTree::Rename(rename) => {
            prefix.push(rename.ident.to_string());
            imports.register(prefix, &rename.rename.to_string(), parent);
            prefix.pop();
        }
        UseTree::Glob(_) => match prefix.as_slice() {
            [super_name] if super_name == "super" => imports.extend(parent),
            [std, process] if std == "std" && process == "process" => {
                imports.command_names.insert("Command".to_string());
            }
            [std, env] if std == "std" && env == "env" => {
                imports.current_exe_names.insert("current_exe".to_string());
            }
            _ => {}
        },
        UseTree::Group(group) => {
            for item in &group.items {
                collect_use_tree(item, prefix, imports, parent);
            }
        }
    }
}

fn command_state(
    expression: &Expr,
    imports: &ImportFacts,
    current_exe_paths: &BTreeSet<String>,
    commands: &BTreeMap<String, CommandState>,
) -> Option<CommandState> {
    match expression {
        Expr::Call(call) if command_constructor(&call.func, imports) => {
            let program = call.args.first()?;
            current_exe_derived(program, imports, current_exe_paths)
                .then_some(CommandState::default())
        }
        Expr::MethodCall(call) => {
            let method = call.method.to_string();
            if terminal_name(&method).is_some() || method == "output" {
                return None;
            }
            let mut state = command_state(&call.receiver, imports, current_exe_paths, commands)?;
            match method.as_str() {
                "stdin" => state.stdin = true,
                "stdout" => state.stdout = true,
                "stderr" => state.stderr = true,
                _ => {}
            }
            Some(state)
        }
        Expr::Path(path) => path
            .path
            .get_ident()
            .and_then(|name| commands.get(&name.to_string()).copied()),
        Expr::Group(group) => command_state(&group.expr, imports, current_exe_paths, commands),
        Expr::Paren(paren) => command_state(&paren.expr, imports, current_exe_paths, commands),
        Expr::Reference(reference) => {
            command_state(&reference.expr, imports, current_exe_paths, commands)
        }
        _ => None,
    }
}

fn current_exe_derived(
    expression: &Expr,
    imports: &ImportFacts,
    current_exe_paths: &BTreeSet<String>,
) -> bool {
    match expression {
        Expr::Call(call) => current_exe_call(&call.func, imports),
        Expr::MethodCall(call)
            if matches!(
                call.method.to_string().as_str(),
                "expect" | "unwrap" | "canonicalize"
            ) =>
        {
            current_exe_derived(&call.receiver, imports, current_exe_paths)
        }
        Expr::Path(path) => path
            .path
            .get_ident()
            .is_some_and(|name| current_exe_paths.contains(&name.to_string())),
        Expr::Group(group) => current_exe_derived(&group.expr, imports, current_exe_paths),
        Expr::Paren(paren) => current_exe_derived(&paren.expr, imports, current_exe_paths),
        Expr::Reference(reference) => {
            current_exe_derived(&reference.expr, imports, current_exe_paths)
        }
        Expr::Try(try_expression) => {
            current_exe_derived(&try_expression.expr, imports, current_exe_paths)
        }
        _ => false,
    }
}

fn command_constructor(expression: &Expr, imports: &ImportFacts) -> bool {
    let Expr::Path(path) = expression else {
        return false;
    };
    let segments = path
        .path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect::<Vec<_>>();
    match segments.as_slice() {
        [std, process, command, new]
            if std == "std" && process == "process" && command == "Command" && new == "new" =>
        {
            true
        }
        [command, new] if new == "new" => imports.command_names.contains(command),
        [process, command, new] if command == "Command" && new == "new" => {
            imports.process_names.contains(process)
        }
        _ => false,
    }
}

fn current_exe_call(expression: &Expr, imports: &ImportFacts) -> bool {
    let Expr::Path(path) = expression else {
        return false;
    };
    let segments = path
        .path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect::<Vec<_>>();
    match segments.as_slice() {
        [std, env, current] if std == "std" && env == "env" && current == "current_exe" => true,
        [env, current] if current == "current_exe" => imports.env_names.contains(env),
        [current] => imports.current_exe_names.contains(current),
        _ => false,
    }
}

fn missing_streams(state: CommandState) -> Vec<&'static str> {
    [
        (!state.stdin).then_some("stdin"),
        (!state.stdout).then_some("stdout"),
        (!state.stderr).then_some("stderr"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub(super) fn terminal_name(method: &str) -> Option<&'static str> {
    match method {
        "spawn" => Some("spawn"),
        "status" => Some("status"),
        _ => None,
    }
}

fn pattern_name(pattern: &Pat) -> Option<String> {
    match pattern {
        Pat::Ident(ident) => Some(ident.ident.to_string()),
        Pat::Paren(paren) => pattern_name(&paren.pat),
        Pat::Reference(reference) => pattern_name(&reference.pat),
        Pat::Type(typed) => pattern_name(&typed.pat),
        _ => None,
    }
}

fn expression_name(expression: &Expr) -> Option<String> {
    let Expr::Path(path) = expression else {
        return None;
    };
    path.path.get_ident().map(ToString::to_string)
}

fn root_command_name(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Path(_) => expression_name(expression),
        Expr::MethodCall(call) => root_command_name(&call.receiver),
        Expr::Group(group) => root_command_name(&group.expr),
        Expr::Paren(paren) => root_command_name(&paren.expr),
        Expr::Reference(reference) => root_command_name(&reference.expr),
        _ => None,
    }
}
