use std::collections::{BTreeSet, HashMap, HashSet};

use crate::error::ShaderError;
use crate::source_map::SourceMap;
use crate::source_provider::ShaderSourceProvider;

/// Output of the preprocessing step.
pub struct PreprocessOutput {
    /// The final WGSL text with all directives resolved.
    pub wgsl: String,
    /// Maps each output line number to its original source file and line.
    pub source_map: SourceMap,
    /// Set of all file paths that contributed to this output (the root + all imports).
    pub dependencies: HashSet<String>,
}

/// Preprocess a WGSL source file, resolving all directives.
///
/// `root_path` is the canonical path of the file being compiled.
/// `root_source` is the WGSL source text of that file.
/// `variant_defines` are symbols injected by the variant system (available to all files).
/// `provider` is used to read imported files.
pub fn preprocess(
    root_path: &str,
    root_source: &str,
    variant_defines: &BTreeSet<String>,
    provider: &dyn ShaderSourceProvider,
) -> Result<PreprocessOutput, ShaderError> {
    let mut preprocessor = Preprocessor::new(variant_defines, provider);
    preprocessor.process_file(root_path, root_source)?;
    Ok(preprocessor.into_output())
}

struct Preprocessor<'a> {
    variant_defines: &'a BTreeSet<String>,
    provider: &'a dyn ShaderSourceProvider,
    import_stack: Vec<String>,
    included: HashSet<String>,
    output_lines: Vec<String>,
    source_map: SourceMap,
    dependencies: HashSet<String>,
}

impl<'a> Preprocessor<'a> {
    fn new(variant_defines: &'a BTreeSet<String>, provider: &'a dyn ShaderSourceProvider) -> Self {
        Self {
            variant_defines,
            provider,
            import_stack: Vec::new(),
            included: HashSet::new(),
            output_lines: Vec::new(),
            source_map: SourceMap::new(),
            dependencies: HashSet::new(),
        }
    }

    fn process_file(&mut self, file_path: &str, source: &str) -> Result<(), ShaderError> {
        self.import_stack.push(file_path.to_string());
        self.dependencies.insert(file_path.to_string());

        let mut defines: HashMap<String, Option<String>> = HashMap::new();
        let mut ifdef_stack: Vec<bool> = Vec::new();

        for (line_index, line) in source.lines().enumerate() {
            let source_line = (line_index + 1) as u32;
            let trimmed = line.trim();

            let is_active = ifdef_stack.is_empty() || ifdef_stack.iter().all(|&v| v);

            if let Some(import_path) = parse_import(trimmed) {
                if is_active {
                    let resolved = resolve_import_path(file_path, import_path);

                    if self.included.contains(&resolved) {
                        // Include guard: already included, skip.
                    } else if self.import_stack.contains(&resolved) {
                        let mut chain = self.import_stack.clone();
                        chain.push(resolved.clone());
                        return Err(ShaderError::CircularImport {
                            chain: chain.join(" -> "),
                        });
                    } else {
                        let imported_source = self.provider.read(&resolved)?;
                        self.process_file(&resolved, &imported_source)?;
                        self.included.insert(resolved);
                    }
                }
            } else if let Some((name, value)) = parse_define(trimmed) {
                if !is_valid_define_name(name) {
                    return Err(ShaderError::InvalidDefine {
                        name: name.to_string(),
                        file: file_path.to_string(),
                        line: source_line,
                    });
                }
                if is_active {
                    defines.insert(name.to_string(), value.map(|v| v.to_string()));
                }
            } else if let Some(symbol) = parse_ifdef(trimmed) {
                let defined = self.variant_defines.contains(symbol) || defines.contains_key(symbol);
                ifdef_stack.push(defined);
            } else if trimmed == "#else" {
                if ifdef_stack.is_empty() {
                    return Err(ShaderError::UnexpectedElse {
                        file: file_path.to_string(),
                        line: source_line,
                    });
                }
                let top = ifdef_stack.last_mut().unwrap();
                *top = !*top;
            } else if trimmed == "#endif" {
                if ifdef_stack.is_empty() {
                    return Err(ShaderError::UnexpectedEndif {
                        file: file_path.to_string(),
                        line: source_line,
                    });
                }
                ifdef_stack.pop();
            } else if is_active {
                let expanded = expand_defines(line, &defines);
                let output_line = (self.output_lines.len() + 1) as u32;
                self.source_map
                    .push(output_line, file_path.to_string(), source_line);
                self.output_lines.push(expanded);
            }
        }

        if !ifdef_stack.is_empty() {
            return Err(ShaderError::UnclosedIfdef {
                file: file_path.to_string(),
            });
        }

        self.import_stack.pop();
        Ok(())
    }

    fn into_output(self) -> PreprocessOutput {
        let wgsl = if self.output_lines.is_empty() {
            String::new()
        } else {
            let mut s = self.output_lines.join("\n");
            s.push('\n');
            s
        };

        PreprocessOutput {
            wgsl,
            source_map: self.source_map,
            dependencies: self.dependencies,
        }
    }
}

/// Parse a `#import "path"` directive. Returns the path string slice if matched.
fn parse_import(trimmed: &str) -> Option<&str> {
    let rest = trimmed.strip_prefix("#import ")?;
    let rest = rest.trim_start();
    if rest.starts_with('"') && rest.ends_with('"') && rest.len() >= 2 {
        Some(&rest[1..rest.len() - 1])
    } else {
        None
    }
}

/// Parse a `#define NAME` or `#define NAME value` directive.
/// Returns (name, Option<value>) if matched.
fn parse_define(trimmed: &str) -> Option<(&str, Option<&str>)> {
    let rest = trimmed.strip_prefix("#define ")?;
    let rest = rest.trim_start();
    if rest.is_empty() {
        return None;
    }
    let mut iter = rest.splitn(2, |c: char| c.is_whitespace());
    let name = iter.next()?;
    if name.is_empty() {
        return None;
    }
    let value = iter.next().map(|v| v.trim()).filter(|v| !v.is_empty());
    Some((name, value))
}

/// Returns `true` if a `#define` name is a valid identifier: starts with a
/// letter or underscore, and contains only alphanumeric characters or
/// underscores. Rejects names like `@FOO`, `123`, or empty strings.
fn is_valid_define_name(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap();
    if !first.is_ascii_alphabetic() && first != '_' {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Parse a `#ifdef SYMBOL` directive. Returns the symbol if matched.
fn parse_ifdef(trimmed: &str) -> Option<&str> {
    let rest = trimmed.strip_prefix("#ifdef ")?;
    let symbol = rest.trim();
    if symbol.is_empty() {
        None
    } else {
        Some(symbol)
    }
}

/// Expand `#define` substitutions in a line using word-boundary matching.
fn expand_defines(line: &str, defines: &HashMap<String, Option<String>>) -> String {
    let mut result = line.to_string();
    for (name, value) in defines {
        if let Some(replacement) = value {
            result = replace_word_boundary(&result, name, replacement);
        }
    }
    result
}

fn replace_word_boundary(text: &str, word: &str, replacement: &str) -> String {
    let mut result = String::new();
    let chars: Vec<char> = text.chars().collect();
    let word_chars: Vec<char> = word.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if i + word_chars.len() <= chars.len()
            && &chars[i..i + word_chars.len()] == word_chars.as_slice()
        {
            let before_ok = i == 0 || !is_word_char(chars[i - 1]);
            let after_ok =
                i + word_chars.len() >= chars.len() || !is_word_char(chars[i + word_chars.len()]);
            if before_ok && after_ok {
                result.push_str(replacement);
                i += word_chars.len();
                continue;
            }
        }
        result.push(chars[i]);
        i += 1;
    }
    result
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Resolve an import path relative to the importing file's directory.
/// Uses simple string-based path normalization (no filesystem access).
pub fn resolve_import_path(importing_file: &str, import_path: &str) -> String {
    let dir = match importing_file.rfind('/') {
        Some(pos) => &importing_file[..pos],
        None => "",
    };

    if dir.is_empty() {
        return normalize_path(import_path);
    }

    normalize_path(&format!("{}/{}", dir, import_path))
}

fn normalize_path(path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            s => segments.push(s),
        }
    }
    segments.join("/")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{preprocess, resolve_import_path};
    use crate::source_provider::InMemorySourceProvider;

    #[test]
    fn passthrough_no_directives() {
        let source = "let x = 1.0;\nlet y = 2.0;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert_eq!(output.wgsl, "let x = 1.0;\nlet y = 2.0;\n");
    }

    #[test]
    fn source_map_matches_output() {
        let source = "line one\nline two\nline three\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        // 3 output lines; source map should have entries for lines 1, 2, 3
        let entry1 = output.source_map.lookup(1).unwrap();
        assert_eq!(entry1.source_file, "test.wgsl");
        assert_eq!(entry1.source_line, 1);

        let entry2 = output.source_map.lookup(2).unwrap();
        assert_eq!(entry2.source_file, "test.wgsl");
        assert_eq!(entry2.source_line, 2);

        let entry3 = output.source_map.lookup(3).unwrap();
        assert_eq!(entry3.source_file, "test.wgsl");
        assert_eq!(entry3.source_line, 3);
    }

    #[test]
    fn define_no_value_creates_flag() {
        let source = "#define FOO\n#ifdef FOO\nlet x = 1.0;\n#endif\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert_eq!(output.wgsl, "let x = 1.0;\n");
    }

    #[test]
    fn define_with_value_expands() {
        let source = "#define EPSILON 0.001\nlet e = EPSILON;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert_eq!(output.wgsl, "let e = 0.001;\n");
    }

    #[test]
    fn define_does_not_propagate_into_imports() {
        let mut provider = InMemorySourceProvider::new();
        // The imported file references THRESHOLD, which is only defined in parent.
        provider.insert("imported.wgsl", "let v = THRESHOLD;");
        let source = "#define THRESHOLD 42\n#import \"imported.wgsl\"\n";
        let defines = BTreeSet::new();
        let output = preprocess("main.wgsl", source, &defines, &provider).unwrap();
        // THRESHOLD should NOT have been replaced in the imported file.
        assert!(output.wgsl.contains("let v = THRESHOLD;"));
        assert!(!output.wgsl.contains("let v = 42;"));
    }

    #[test]
    fn define_only_expands_after_definition() {
        // The line before #define should not be expanded.
        let source = "let before = EPSILON;\n#define EPSILON 0.001\nlet after = EPSILON;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        let lines: Vec<&str> = output.wgsl.lines().collect();
        assert_eq!(lines[0], "let before = EPSILON;");
        assert_eq!(lines[1], "let after = 0.001;");
    }

    #[test]
    fn multiple_defines() {
        let source = "#define A 1.0\n#define B 2.0\nlet x = A + B;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert_eq!(output.wgsl, "let x = 1.0 + 2.0;\n");
    }

    #[test]
    fn ifdef_true_path() {
        let source = "#define DEBUG\n#ifdef DEBUG\nlet debug = true;\n#endif\nlet other = 1;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert!(output.wgsl.contains("let debug = true;"));
        assert!(output.wgsl.contains("let other = 1;"));
    }

    #[test]
    fn ifdef_false_path() {
        let source = "#ifdef DEBUG\nlet debug = true;\n#endif\nlet other = 1;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert!(!output.wgsl.contains("let debug = true;"));
        assert!(output.wgsl.contains("let other = 1;"));
    }

    #[test]
    fn ifdef_else_branch() {
        let source = "#ifdef RELEASE\nlet mode = 0;\n#else\nlet mode = 1;\n#endif\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert!(!output.wgsl.contains("let mode = 0;"));
        assert!(output.wgsl.contains("let mode = 1;"));
    }

    #[test]
    fn nested_ifdef() {
        let source = [
            "#define OUTER",
            "#ifdef OUTER",
            "#define INNER",
            "#ifdef INNER",
            "let x = 1;",
            "#endif",
            "let y = 2;",
            "#endif",
            "let z = 3;",
        ]
        .join("\n");
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", &source, &defines, &provider).unwrap();
        assert!(output.wgsl.contains("let x = 1;"));
        assert!(output.wgsl.contains("let y = 2;"));
        assert!(output.wgsl.contains("let z = 3;"));
    }

    #[test]
    fn ifdef_checks_variant_defines() {
        let source = "#ifdef VARIANT_FLAG\nlet v = 99;\n#endif\n";
        let provider = InMemorySourceProvider::new();
        let mut defines = BTreeSet::new();
        defines.insert("VARIANT_FLAG".to_string());
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert!(output.wgsl.contains("let v = 99;"));
    }

    #[test]
    fn unclosed_ifdef_error() {
        let source = "#ifdef DEBUG\nlet x = 1;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let result = preprocess("test.wgsl", source, &defines, &provider);
        assert!(matches!(
            result,
            Err(crate::error::ShaderError::UnclosedIfdef { .. })
        ));
    }

    #[test]
    fn unexpected_else_error() {
        let source = "let x = 1;\n#else\nlet y = 2;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let result = preprocess("test.wgsl", source, &defines, &provider);
        assert!(matches!(
            result,
            Err(crate::error::ShaderError::UnexpectedElse { .. })
        ));
    }

    #[test]
    fn unexpected_endif_error() {
        let source = "let x = 1;\n#endif\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let result = preprocess("test.wgsl", source, &defines, &provider);
        assert!(matches!(
            result,
            Err(crate::error::ShaderError::UnexpectedEndif { .. })
        ));
    }

    #[test]
    fn import_basic() {
        let mut provider = InMemorySourceProvider::new();
        provider.insert("common.wgsl", "fn helper() -> f32 { return 1.0; }");
        let source = "#import \"common.wgsl\"\nfn main() { let x = helper(); }";
        let defines = BTreeSet::new();
        let output = preprocess("main.wgsl", source, &defines, &provider).unwrap();
        assert!(output.wgsl.contains("fn helper()"));
        assert!(output.wgsl.contains("fn main()"));
        assert!(output.dependencies.contains("common.wgsl"));
    }

    #[test]
    fn import_include_guard() {
        let mut provider = InMemorySourceProvider::new();
        provider.insert("util.wgsl", "fn util() {}");
        // Import the same file twice; it should appear only once in the output.
        let source = "#import \"util.wgsl\"\n#import \"util.wgsl\"\nfn main() {}";
        let defines = BTreeSet::new();
        let output = preprocess("main.wgsl", source, &defines, &provider).unwrap();
        let count = output.wgsl.matches("fn util()").count();
        assert_eq!(count, 1);
    }

    #[test]
    fn import_not_found_error() {
        let provider = InMemorySourceProvider::new();
        let source = "#import \"missing.wgsl\"\nfn main() {}";
        let defines = BTreeSet::new();
        let result = preprocess("main.wgsl", source, &defines, &provider);
        assert!(matches!(
            result,
            Err(crate::error::ShaderError::ImportNotFound { .. })
        ));
    }

    #[test]
    fn import_circular_error() {
        let mut provider = InMemorySourceProvider::new();
        // a.wgsl imports b.wgsl, b.wgsl imports a.wgsl
        provider.insert("a.wgsl", "#import \"b.wgsl\"\nfn a() {}");
        provider.insert("b.wgsl", "#import \"a.wgsl\"\nfn b() {}");
        let source = "#import \"a.wgsl\"\nfn main() {}";
        let defines = BTreeSet::new();
        let result = preprocess("main.wgsl", source, &defines, &provider);
        assert!(matches!(
            result,
            Err(crate::error::ShaderError::CircularImport { .. })
        ));
    }

    #[test]
    fn import_relative_path() {
        let mut provider = InMemorySourceProvider::new();
        provider.insert("shaders/common/math.wgsl", "fn math_fn() {}");
        // pbr.wgsl imports ../common/math.wgsl which resolves to shaders/common/math.wgsl
        let source = "#import \"../common/math.wgsl\"\nfn pbr() {}";
        let defines = BTreeSet::new();
        let output = preprocess("shaders/pbr/pbr.wgsl", source, &defines, &provider).unwrap();
        assert!(output.wgsl.contains("fn math_fn()"));
        assert!(output.dependencies.contains("shaders/common/math.wgsl"));
    }

    #[test]
    fn resolve_import_path_relative() {
        let resolved = resolve_import_path("shaders/pbr/pbr.wgsl", "../common/math.wgsl");
        assert_eq!(resolved, "shaders/common/math.wgsl");
    }

    #[test]
    fn word_boundary_define_no_partial_match() {
        // EPSILON should not match inside MY_EPSILON
        let source = "#define EPSILON 0.001\nlet a = MY_EPSILON + EPSILON;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert!(output.wgsl.contains("MY_EPSILON"));
        assert!(output.wgsl.contains("0.001"));
        // MY_EPSILON should remain unexpanded
        assert!(!output.wgsl.contains("MY_0.001"));
    }

    #[test]
    fn nested_ifdef_outer_false_inner_true() {
        // When outer is false, inner content must NOT appear even if inner condition is true.
        let source = [
            "#ifdef OUTER",
            "#define INNER",
            "#ifdef INNER",
            "let x = 1;",
            "#endif",
            "#endif",
        ]
        .join("\n");
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", &source, &defines, &provider).unwrap();
        assert!(output.wgsl.is_empty() || !output.wgsl.contains("let x = 1;"));
    }

    #[test]
    fn ifdef_forward_reference_define() {
        // #ifdef for a symbol defined AFTER the #ifdef should be false.
        let source = "#ifdef LATE\nlet x = 1;\n#endif\n#define LATE\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert!(!output.wgsl.contains("let x = 1;"));
    }

    #[test]
    fn define_in_import_does_not_leak_to_parent() {
        let mut provider = InMemorySourceProvider::new();
        provider.insert("child.wgsl", "#define CHILD_VAL 99\nlet child = CHILD_VAL;");
        let source = "#import \"child.wgsl\"\nlet parent = CHILD_VAL;\n";
        let defines = BTreeSet::new();
        let output = preprocess("main.wgsl", source, &defines, &provider).unwrap();
        // child.wgsl should have expanded CHILD_VAL to 99
        assert!(output.wgsl.contains("let child = 99;"));
        // parent line should NOT have CHILD_VAL expanded
        assert!(output.wgsl.contains("let parent = CHILD_VAL;"));
    }

    #[test]
    fn define_rejects_at_prefix() {
        let source = "#define @FOO 1\nlet x = @FOO;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let result = preprocess("test.wgsl", source, &defines, &provider);
        assert!(matches!(
            result,
            Err(crate::error::ShaderError::InvalidDefine { .. })
        ));
    }

    #[test]
    fn define_rejects_numeric_start() {
        let source = "#define 123FOO 1\nlet x = 1;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let result = preprocess("test.wgsl", source, &defines, &provider);
        assert!(matches!(
            result,
            Err(crate::error::ShaderError::InvalidDefine { .. })
        ));
    }

    #[test]
    fn define_accepts_underscore_prefix() {
        let source = "#define _FOO 1\nlet x = _FOO;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert!(output.wgsl.contains("let x = 1;"));
    }

    #[test]
    fn define_accepts_normal_identifier() {
        let source = "#define MAX_LIGHTS 256\nlet x = MAX_LIGHTS;\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let output = preprocess("test.wgsl", source, &defines, &provider).unwrap();
        assert!(output.wgsl.contains("let x = 256;"));
    }

    #[test]
    fn define_rejects_special_chars() {
        let source = "#define FOO-BAR 1\n";
        let provider = InMemorySourceProvider::new();
        let defines = BTreeSet::new();
        let result = preprocess("test.wgsl", source, &defines, &provider);
        assert!(matches!(
            result,
            Err(crate::error::ShaderError::InvalidDefine { .. })
        ));
    }
}
