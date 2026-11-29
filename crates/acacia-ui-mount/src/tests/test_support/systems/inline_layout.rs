pub fn assert_close(actual: f32, expected: f32, label: &str) {
    assert!(
        (actual - expected).abs() <= 0.5,
        "{label}: expected {expected}, got {actual}"
    );
}

pub const TWO_CONTEXTS: &str = r#"
    <style>
        html, body { display: flex; width: 100%; height: 100%; margin: 0; }
        body { flex-direction: column; }
        div { font-size: 16px; line-height: 20px; }
        .big { font-size: 30px; line-height: 36px; }
    </style>
    <div id="restyled">restyled words</div>
    <div id="untouched">untouched words</div>
"#;
