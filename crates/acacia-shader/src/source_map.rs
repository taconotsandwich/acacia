/// A single mapping from an output line to its original source location.
#[derive(Debug, Clone)]
pub struct SourceMapping {
    pub output_line: u32,
    pub source_file: String,
    pub source_line: u32,
}

/// Maps preprocessor output lines back to original source files and line numbers.
#[derive(Debug, Clone, Default)]
pub struct SourceMap {
    mappings: Vec<SourceMapping>,
}

impl SourceMap {
    /// Creates an empty source map.
    pub fn new() -> Self {
        Self {
            mappings: Vec::new(),
        }
    }

    /// Adds a mapping. Mappings must be pushed in ascending `output_line` order.
    pub fn push(&mut self, output_line: u32, source_file: String, source_line: u32) {
        self.mappings.push(SourceMapping {
            output_line,
            source_file,
            source_line,
        });
    }

    /// Binary-searches for the mapping whose `output_line` exactly matches the
    /// given value. Returns `None` if no exact match exists.
    pub fn lookup(&self, output_line: u32) -> Option<&SourceMapping> {
        self.mappings
            .binary_search_by_key(&output_line, |m| m.output_line)
            .ok()
            .map(|idx| &self.mappings[idx])
    }

    /// Scans each line of `error_message` for `:N:` patterns (common in
    /// wgpu/naga error output), looks up `N` in the source map, and appends a
    /// `[file:line]` note when a mapping is found. Lines that contain no
    /// recognised pattern are passed through unchanged.
    pub fn rewrite_error(&self, error_message: &str) -> String {
        let mut result = String::new();
        for line in error_message.lines() {
            if !result.is_empty() {
                result.push('\n');
            }
            if let Some(output_line) = extract_line_number(line) {
                if let Some(mapping) = self.lookup(output_line) {
                    result.push_str(line);
                    result.push_str(&format!(
                        " [{}:{}]",
                        mapping.source_file, mapping.source_line
                    ));
                    continue;
                }
            }
            result.push_str(line);
        }
        result
    }
}

/// Scans `line` for the first `:N:` pattern where N is one or more ASCII
/// digits. Returns the parsed number, or `None` if no such pattern exists.
fn extract_line_number(line: &str) -> Option<u32> {
    let bytes = line.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b':' {
            let start = i + 1;
            if start >= bytes.len() {
                continue;
            }
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end > start && end < bytes.len() && bytes[end] == b':' {
                if let Ok(n) = line[start..end].parse::<u32>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_exact_line() {
        let mut map = SourceMap::new();
        map.push(1, "main.wgsl".to_string(), 10);
        map.push(2, "main.wgsl".to_string(), 20);
        map.push(3, "main.wgsl".to_string(), 30);

        let mapping = map.lookup(2).expect("should find line 2");
        assert_eq!(mapping.source_file, "main.wgsl");
        assert_eq!(mapping.source_line, 20);
    }

    #[test]
    fn lookup_missing_returns_none() {
        let mut map = SourceMap::new();
        map.push(1, "main.wgsl".to_string(), 5);
        map.push(3, "main.wgsl".to_string(), 7);
        map.push(5, "main.wgsl".to_string(), 9);

        assert!(map.lookup(4).is_none());
    }

    #[test]
    fn lookup_empty_map() {
        let map = SourceMap::new();
        assert!(map.lookup(1).is_none());
    }

    #[test]
    fn rewrite_single_file_error() {
        let mut map = SourceMap::new();
        for output_line in 1..=5 {
            map.push(output_line, "shader.wgsl".to_string(), output_line);
        }

        let error = "error: :3:5 invalid expression";
        let rewritten = map.rewrite_error(error);

        assert!(
            rewritten.contains("[shader.wgsl:3]"),
            "expected [shader.wgsl:3] in: {rewritten}"
        );
    }

    #[test]
    fn rewrite_multi_file_error() {
        let mut map = SourceMap::new();
        // Lines 1-3 from common.wgsl (source lines 1-3)
        map.push(1, "common.wgsl".to_string(), 1);
        map.push(2, "common.wgsl".to_string(), 2);
        map.push(3, "common.wgsl".to_string(), 3);
        // Lines 4-6 from main.wgsl (source lines 1-3)
        map.push(4, "main.wgsl".to_string(), 1);
        map.push(5, "main.wgsl".to_string(), 2);
        map.push(6, "main.wgsl".to_string(), 3);

        let error = "error: :5:1 undefined variable";
        let rewritten = map.rewrite_error(error);

        assert!(
            rewritten.contains("[main.wgsl:2]"),
            "expected [main.wgsl:2] in: {rewritten}"
        );
    }
}
