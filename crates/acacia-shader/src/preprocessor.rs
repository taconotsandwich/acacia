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
/// Names beginning with `@` are absolute module paths. Resolution uses simple
/// string-based path normalization and never accesses the filesystem.
pub fn resolve_import_path(importing_file: &str, import_path: &str) -> String {
    if import_path.starts_with('@') {
        return normalize_path(import_path);
    }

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
#[path = "tests/preprocessor/mod.rs"]
mod tests;
