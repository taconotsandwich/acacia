//! What the editor does to an authored document: read it, stamp identities on
//! it, edit it in place, and refuse anything the importer would.

mod authoring;
mod composition;
mod stylesheets;
mod templates;

/// A small authored document with an embedded stylesheet, three identified
/// elements, and nothing else to distract an assertion.
pub(super) const MARKUP: &str = r#"<!DOCTYPE html><html>
  <head>
    <style>
      #panel { width: 240px; }
    </style>
  </head>
  <body>
    <div acacia-id="panel" id="panel" class="root">
      <label acacia-id="title">Title</label>
      <button acacia-id="start" class="primary">Start</button>
    </div>
  </body>
</html>
"#;

/// A hand-authored document carrying the fidelity-sensitive constructs a
/// regenerating serializer would destroy: a doctype, a leading comment, and
/// an inline `<style>` block with its own comment.
pub(super) const RICH: &str = "<!doctype html>\n<!-- hand authored hud -->\n<html>\n  <head>\n    <style>\n      #panel { width: 240px; }\n      /* keep me verbatim */\n    </style>\n  </head>\n  <body>\n    <div acacia-id=\"panel\" id=\"panel\" class=\"root\">\n      <label acacia-id=\"title\">Title</label>\n      <button acacia-id=\"start\" class=\"primary\">Start</button>\n    </div>\n  </body>\n</html>\n";

/// The authoring outline of `markup`, the way the inspector reads it.
pub(super) fn outline(markup: &str) -> Vec<crate::ui_document::UIDocumentOutlineRow> {
    crate::ui_document::outline_rows(&crate::ui_document::ui_source(markup))
}
