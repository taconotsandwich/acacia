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
