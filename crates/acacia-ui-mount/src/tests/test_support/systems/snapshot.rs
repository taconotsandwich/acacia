pub const MARKUP: &str = r#"<html><head><style>
    html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
    acacia-list-view { width: 200px; height: 100px; } .row { height: 40px; }
    </style><template name="row"><div id="row" class="row" data-item-key="$key">
    <span id="position" focusable="true" data-bind-text="$index"></span></div></template></head><body>
    <acacia-list-view id="list" aria-multiselectable="true" data-items="rows" data-item-template="row" estimated-item-height="20" overscan="1"></acacia-list-view>
    </body></html>"#;
