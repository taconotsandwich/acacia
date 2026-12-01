use std::fmt::Write as _;
use std::path::PathBuf;

#[derive(Clone)]
struct KeySpec<'a> {
    action: &'a str,
    label: &'a str,
}

fn char_key(label: &str) -> KeySpec<'_> {
    // action prefix "char:" is prepended automatically when generating HTML
    KeySpec { action: label, label }
}

fn ctrl_key<'a>(action: &'a str, label: &'a str) -> KeySpec<'a> {
    KeySpec { action, label }
}

fn render_markup(rows: &[Vec<(String, String)>]) -> String {
    let mut html = String::from(
        r#"<html><head><style>
#osk-backdrop { width: 100%; height: 100%; display: flex; flex-direction: column; justify-content: flex-end; }
#osk-panel {
    width: 100%; height: 220px; display: flex; flex-direction: column;
    padding: 10px; gap: 6px; background-color: #1b202b;
}
#osk-preview { height: 30px; padding: 4px 8px; background-color: #11151d; display: flex; align-items: center; }
#osk-draft { font-size: 16px; color: #f4f7fb; }
.osk-row { display: flex; flex-direction: row; gap: 6px; height: 34px; width: 100%; }
.osk-key { flex-grow: 1; height: 34px; background-color: #2c3445; color: #f4f7fb; font-size: 14px; }
.osk-key:focus { background-color: #4f7cff; }
</style></head><body><div id="osk-backdrop">
<div id="osk-panel" focus-scope="modal">
<div id="osk-preview"><p id="osk-draft"> </p></div>"#,
    );

    for (r, row) in rows.iter().enumerate() {
        html.push_str(r#"<div class="osk-row">"#);
        for (c, (key_attr, label)) in row.iter().enumerate() {
            let id = format!("osk-r{r}-c{c}");
            let left_c = c.saturating_sub(1);
            let right_c = (c + 1).min(row.len() - 1);
            let up_r = r.saturating_sub(1);
            let down_r = (r + 1).min(rows.len() - 1);
            let up_c = c.min(rows[up_r].len() - 1);
            let down_c = c.min(rows[down_r].len() - 1);
            let default_attr = if r == 0 && c == 0 { " default-focus" } else { "" };
            let escaped_key = escape_xml(key_attr);
            let escaped_label = escape_xml(label);
            let _ = write!(
                html,
                r#"<button id="{id}" class="osk-key" data-osk-key="{escaped_key}""#
            );
            let _ = write!(html, r##" navigation-left="#osk-r{r}-c{left_c}""##);
            let _ = write!(html, r##" navigation-right="#osk-r{r}-c{right_c}""##);
            let _ = write!(html, r##" navigation-up="#osk-r{up_r}-c{up_c}""##);
            let _ = write!(html, r##" navigation-down="#osk-r{down_r}-c{down_c}""##);
            let _ = write!(html, "{default_attr}>{escaped_label}</button>");
        }
        html.push_str("</div>");
    }
    html.push_str("</div></div></body></html>");
    html
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
    out
}

fn row_specs(specs: &[KeySpec<'_>], is_chars: bool) -> Vec<(String, String)> {
    specs
        .iter()
        .map(|spec| {
            let key = if is_chars
                && !matches!(
                    spec.action,
                    "shift" | "symbols" | "space" | "backspace" | "done" | "cancel"
                ) {
                format!("char:{}", spec.action)
            } else {
                spec.action.to_owned()
            };
            (key, spec.label.to_owned())
        })
        .collect()
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("engine authoring manifest");
    let compile_layout = |name: &str, rows: &[Vec<(String, String)>]| {
        let markup = render_markup(rows);
        let source_name = format!("{name}.html");
        let doc = acacia_ui_compiler::compile_ui_document(&source_name, &markup, &manifest)
            .unwrap_or_else(|err| panic!("failed to compile OSK template {name}: {err}"));
        let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR set"));
        std::fs::write(out_dir.join(format!("{name}.uic")), doc.to_bytes()).expect("write compiled OSK");
    };

    let qwerty_r0 = ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"].map(char_key);
    let qwerty_r1 = ["a", "s", "d", "f", "g", "h", "j", "k", "l"].map(char_key);
    let bottom = [
        ctrl_key("symbols", "123"),
        ctrl_key("space", "Space"),
        ctrl_key("backspace", "Del"),
        ctrl_key("done", "Done"),
        ctrl_key("cancel", "Cancel"),
    ];

    let text_rows = vec![
        row_specs(&qwerty_r0, true),
        row_specs(&[qwerty_r1.as_slice(), &[char_key("-")]].concat(), true),
        row_specs(
            &[
                &[ctrl_key("shift", "Shift")],
                ["z", "x", "c", "v", "b", "n", "m", "."].map(char_key).as_slice(),
            ]
            .concat(),
            true,
        ),
        row_specs(&bottom, false),
    ];
    compile_layout("osk_text", &text_rows);

    let email_rows = vec![
        row_specs(&qwerty_r0, true),
        row_specs(&[qwerty_r1.as_slice(), &[char_key("@")]].concat(), true),
        row_specs(
            &[
                &[ctrl_key("shift", "Shift")],
                ["z", "x", "c", "v", "b", "n", "m", ".", "_"].map(char_key).as_slice(),
            ]
            .concat(),
            true,
        ),
        row_specs(&bottom, false),
    ];
    compile_layout("osk_email", &email_rows);

    let url_rows = vec![
        row_specs(&qwerty_r0, true),
        row_specs(&[qwerty_r1.as_slice(), &[char_key("/")]].concat(), true),
        row_specs(
            &[
                &[ctrl_key("shift", "Shift")],
                ["z", "x", "c", "v", "b", "n", "m", ".", ":"].map(char_key).as_slice(),
            ]
            .concat(),
            true,
        ),
        row_specs(&bottom, false),
    ];
    compile_layout("osk_url", &url_rows);

    let number_rows = vec![
        row_specs(&["1", "2", "3", "4", "5"].map(char_key), true),
        row_specs(&["6", "7", "8", "9", "0"].map(char_key), true),
        row_specs(
            &[
                ctrl_key("backspace", "Del"),
                ctrl_key("done", "Done"),
                ctrl_key("cancel", "Cancel"),
            ],
            false,
        ),
    ];
    compile_layout("osk_number", &number_rows);

    let decimal_rows = vec![
        row_specs(&["1", "2", "3", "4", "5"].map(char_key), true),
        row_specs(&["6", "7", "8", "9", "0"].map(char_key), true),
        row_specs(
            &[
                char_key("."),
                char_key("-"),
                ctrl_key("backspace", "Del"),
                ctrl_key("done", "Done"),
                ctrl_key("cancel", "Cancel"),
            ],
            true,
        ),
    ];
    compile_layout("osk_decimal", &decimal_rows);

    let phone_rows = vec![
        row_specs(&["1", "2", "3", "+"].map(char_key), true),
        row_specs(&["4", "5", "6", "-"].map(char_key), true),
        row_specs(&["7", "8", "9", "*"].map(char_key), true),
        row_specs(
            &[
                char_key("0"),
                char_key("#"),
                ctrl_key("backspace", "Del"),
                ctrl_key("done", "Done"),
                ctrl_key("cancel", "Cancel"),
            ],
            true,
        ),
    ];
    compile_layout("osk_phone", &phone_rows);
}
