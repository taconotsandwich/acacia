#[test]
fn graph_layout_constants_mirror_the_rust_projection_consts() {
    let rust_src = include_str!("../../../../acacia-editor-host/src/graph_projection.rs");
    let slint_src = include_str!("../../../ui/panels/graph/node.slint");

    // `const NAME: f32 = <n>;` -> <n>.
    fn rust_const_px(src: &str, name: &str) -> f32 {
        let marker = format!("const {name}: f32 = ");
        let start = src
            .find(&marker)
            .unwrap_or_else(|| panic!("graph_projection.rs is missing `{marker}`"))
            + marker.len();
        let rest = &src[start..];
        let end = rest
            .find(';')
            .unwrap_or_else(|| panic!("`{name}` const is not terminated"));
        rest[..end]
            .trim()
            .parse::<f32>()
            .unwrap_or_else(|_| panic!("`{name}` is not a plain f32 literal"))
    }

    // `<name>: <n>px;` in the GraphMetrics global -> <n>. The `<name>: ` colon
    // form only appears on the definition; every consumer reads it as
    // `GraphMetrics.<name> * ...` with no trailing colon, so the first hit is
    // the global's value.
    fn slint_metric_px(src: &str, name: &str) -> f32 {
        let marker = format!("{name}: ");
        let start = src
            .find(&marker)
            .unwrap_or_else(|| panic!("graph.slint GraphMetrics is missing `{marker}`"))
            + marker.len();
        let rest = &src[start..];
        let end = rest
            .find("px;")
            .unwrap_or_else(|| panic!("`{name}` metric is not a plain `<n>px;` length"));
        rest[..end]
            .trim()
            .parse::<f32>()
            .unwrap_or_else(|_| panic!("`{name}` metric is not a plain px literal"))
    }

    assert_eq!(
        slint_metric_px(slint_src, "node-header-height"),
        rust_const_px(rust_src, "NODE_HEADER_HEIGHT"),
        "GraphMetrics.node-header-height must mirror NODE_HEADER_HEIGHT"
    );
    assert_eq!(
        slint_metric_px(slint_src, "property-row-height"),
        rust_const_px(rust_src, "PROPERTY_ROW_HEIGHT"),
        "GraphMetrics.property-row-height must mirror PROPERTY_ROW_HEIGHT"
    );
}
