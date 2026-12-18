pub const MARKUP: &str = r#"<!DOCTYPE html><html><head><style>
    html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
    acacia-list-view { width: 200px; height: 100px; }
    .row { min-height: 40px; contain-intrinsic-block-size: auto 20px; }
    </style><template name="row"><div id="row" class="row" acacia-item-key="$key">
    <span id="position" tabindex="0" acacia-bind-text="$index"></span></div></template></head><body>
    <acacia-list-view id="list" aria-multiselectable="true" acacia-items="rows" acacia-item-template="row" acacia-overscan="1"></acacia-list-view>
    </body></html>"#;
