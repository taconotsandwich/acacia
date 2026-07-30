use tree_sitter::{Node, Parser, Tree};

const MAX_JAVASCRIPT_SOURCE_BYTES: usize = 8 * 1024 * 1024;

pub(super) fn require_exported_function(source: &str, name: &str) -> Result<(), String> {
    let tree = parse_module(source)?;
    let root = tree.root_node();
    let mut cursor = root.walk();
    for statement in root.named_children(&mut cursor) {
        if direct_named_function_export(statement, source, name)?.is_some() {
            return Ok(());
        }
    }
    Err(format!(
        "shipped JavaScript has no ES-module function export named `{name}`"
    ))
}

pub(super) fn require_exported_function_calls_wasm_member(
    source: &str,
    name: &str,
) -> Result<(), String> {
    let tree = parse_module(source)?;
    let root = tree.root_node();
    let mut cursor = root.walk();
    for statement in root.named_children(&mut cursor) {
        let Some(declaration) = direct_named_function_export(statement, source, name)? else {
            continue;
        };
        let body = declaration
            .child_by_field_name("body")
            .ok_or_else(|| format!("exported JavaScript function `{name}` has no body"))?;
        if contains_exact_wasm_member_call(body, source, name)? {
            return Ok(());
        }
        return Err(format!(
            "exported JavaScript function `{name}` does not call exact WASM member \
             `wasm.{name}`"
        ));
    }
    Err(format!(
        "shipped JavaScript has no ES-module function export named `{name}`"
    ))
}

fn parse_module(source: &str) -> Result<Tree, String> {
    require_source_within_limit(source)?;
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_javascript::LANGUAGE.into())
        .map_err(|error| format!("load JavaScript grammar: {error}"))?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| "JavaScript parser returned no syntax tree".to_owned())?;
    let root = tree.root_node();
    if root.has_error() {
        let error = first_syntax_error(root).unwrap_or(root);
        let position = error.start_position();
        return Err(format!(
            "shipped JavaScript is not a valid ES module near line {}, column {}",
            position.row + 1,
            position.column + 1
        ));
    }
    Ok(tree)
}

fn require_source_within_limit(source: &str) -> Result<(), String> {
    if source.len() > MAX_JAVASCRIPT_SOURCE_BYTES {
        return Err(format!(
            "shipped JavaScript source is {} bytes, exceeding the \
             {MAX_JAVASCRIPT_SOURCE_BYTES}-byte parser limit",
            source.len()
        ));
    }
    Ok(())
}

fn first_syntax_error(root: Node<'_>) -> Option<Node<'_>> {
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        if node.is_error() || node.is_missing() {
            return Some(node);
        }
        for child_index in (0..node.child_count()).rev() {
            if let Some(child) = node.child(child_index) {
                pending.push(child);
            }
        }
    }
    None
}

fn direct_named_function_export<'tree>(
    statement: Node<'tree>,
    source: &str,
    expected_name: &str,
) -> Result<Option<Node<'tree>>, String> {
    if statement.kind() != "export_statement" || has_default_keyword(statement) {
        return Ok(None);
    }
    let Some(declaration) = statement.child_by_field_name("declaration") else {
        return Ok(None);
    };
    if declaration.kind() != "function_declaration" {
        return Ok(None);
    }
    let Some(name) = declaration.child_by_field_name("name") else {
        return Ok(None);
    };
    let name = name
        .utf8_text(source.as_bytes())
        .map_err(|_| "exported JavaScript function name is not UTF-8".to_owned())?;
    Ok((name == expected_name).then_some(declaration))
}

fn contains_exact_wasm_member_call(
    body: Node<'_>,
    source: &str,
    expected_name: &str,
) -> Result<bool, String> {
    let mut pending = body.children(&mut body.walk()).collect::<Vec<_>>();
    while let Some(node) = pending.pop() {
        if is_function_boundary(node) {
            continue;
        }
        if node.kind() == "call_expression" {
            let Some(function) = node.child_by_field_name("function") else {
                continue;
            };
            if function.kind() == "member_expression"
                && exact_identifier_field(function, "object", source)? == Some("wasm")
                && exact_identifier_field(function, "property", source)? == Some(expected_name)
            {
                return Ok(true);
            }
        }
        let mut cursor = node.walk();
        pending.extend(node.children(&mut cursor));
    }
    Ok(false)
}

fn exact_identifier_field<'source>(
    node: Node<'_>,
    field: &str,
    source: &'source str,
) -> Result<Option<&'source str>, String> {
    let Some(identifier) = node.child_by_field_name(field) else {
        return Ok(None);
    };
    if !matches!(identifier.kind(), "identifier" | "property_identifier") {
        return Ok(None);
    }
    identifier
        .utf8_text(source.as_bytes())
        .map(Some)
        .map_err(|_| format!("JavaScript {field} identifier is not UTF-8"))
}

fn is_function_boundary(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "function_declaration"
            | "function_expression"
            | "generator_function"
            | "generator_function_declaration"
            | "arrow_function"
            | "method_definition"
    )
}

fn has_default_keyword(statement: Node<'_>) -> bool {
    (0..statement.child_count()).any(|index| {
        statement
            .child(index)
            .is_some_and(|child| child.kind() == "default")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = "acacia_runtime_run_web";

    #[test]
    fn exact_named_function_exports_qualify() {
        for source in [
            "export function acacia_runtime_run_web() { return 1; }",
            "export async function acacia_runtime_run_web(project, world) { await boot(project); return world; }",
            "import init from './runtime.js';\nconst matcher = /a{1,2}/u;\nexport async function acacia_runtime_run_web() { return `${matcher}:${await init()}`; }",
        ] {
            require_exported_function(source, ENTRY).unwrap();
        }
    }

    #[test]
    fn generated_glue_must_call_the_exact_wasm_entry_member() {
        require_exported_function_calls_wasm_member(
            "export function acacia_runtime_run_web(a) { return wasm.acacia_runtime_run_web(a); }",
            ENTRY,
        )
        .unwrap();

        for source in [
            "export function acacia_runtime_run_web() { return 1; }",
            "export function acacia_runtime_run_web() { return other.acacia_runtime_run_web(); }",
            "export function acacia_runtime_run_web() { return wasm.acacia_runtime_run_web; }",
            "export function acacia_runtime_run_web() { function dormant() { return wasm.acacia_runtime_run_web(); } return 1; }",
            "export function acacia_runtime_run_web() { return wasm['acacia_runtime_run_web'](); }",
        ] {
            assert!(
                require_exported_function_calls_wasm_member(source, ENTRY).is_err(),
                "{source}"
            );
        }
    }

    #[test]
    fn comments_strings_and_non_direct_function_bindings_do_not_qualify() {
        for source in [
            "// export function acacia_runtime_run_web() {}\nconst value = 1;",
            "\"export function acacia_runtime_run_web() {}\";",
            "`export function acacia_runtime_run_web() {}`;",
            "function acacia_runtime_run_web() {}",
            "export const acacia_runtime_run_web = () => {};",
            "function local() {}; export { local as acacia_runtime_run_web };",
            "export default function acacia_runtime_run_web() {}",
            "export function *acacia_runtime_run_web() {}",
        ] {
            assert!(
                require_exported_function(source, ENTRY).is_err(),
                "{source}"
            );
        }
    }

    #[test]
    fn malformed_es_module_syntax_cannot_qualify() {
        for source in [
            "export function acacia_runtime_run_web( {}",
            "export function acacia_runtime_run_web() {",
            "export function acacia_runtime_run_web() { const value = ; }",
            "export function acacia_runtime_run_web() {} }",
            "export function acacia_runtime_run_web() { return /unterminated; }",
            "/* never closes\nexport function acacia_runtime_run_web() {}",
            "\"never closes\nexport function acacia_runtime_run_web() {}",
        ] {
            let error = require_exported_function(source, ENTRY).unwrap_err();
            assert!(
                error.starts_with("shipped JavaScript is not a valid ES module"),
                "{source:?} produced unexpected error: {error}"
            );
        }
    }

    #[test]
    fn nested_function_declarations_do_not_masquerade_as_module_exports() {
        let source =
            "if (enabled) { function acacia_runtime_run_web() {} }\nexport function other() {}";
        assert_eq!(
            require_exported_function(source, ENTRY).unwrap_err(),
            "shipped JavaScript has no ES-module function export named `acacia_runtime_run_web`"
        );
    }

    #[test]
    fn javascript_parser_input_is_bounded_at_the_exact_reviewed_limit() {
        let at_limit = " ".repeat(MAX_JAVASCRIPT_SOURCE_BYTES);
        require_source_within_limit(&at_limit).unwrap();

        let over_limit = " ".repeat(MAX_JAVASCRIPT_SOURCE_BYTES + 1);
        assert_eq!(
            require_source_within_limit(&over_limit).unwrap_err(),
            format!(
                "shipped JavaScript source is {} bytes, exceeding the \
                 {MAX_JAVASCRIPT_SOURCE_BYTES}-byte parser limit",
                MAX_JAVASCRIPT_SOURCE_BYTES + 1
            )
        );
        assert_eq!(
            require_exported_function(&over_limit, ENTRY).unwrap_err(),
            format!(
                "shipped JavaScript source is {} bytes, exceeding the \
                 {MAX_JAVASCRIPT_SOURCE_BYTES}-byte parser limit",
                MAX_JAVASCRIPT_SOURCE_BYTES + 1
            )
        );
    }
}
