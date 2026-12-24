use std::sync::Arc;

use acacia_web_bundle_server::{
    PageConsole, PageConsoleLevel, PageConsoleLine, PageConsoleOutput, WebBundleRoutes, WebBundleServer,
    WebBundleServerOptions,
};

use crate::{bundle, get, plain, post};

/// The most text of one page that waits to be taken.
const MAX_WAITING_BYTES: usize = 16 * 1024 * 1024;

fn line(level: PageConsoleLevel, message: &str) -> PageConsoleLine {
    PageConsoleLine {
        level,
        message: message.to_owned(),
    }
}

fn whole(lines: Vec<PageConsoleLine>) -> PageConsoleOutput {
    PageConsoleOutput {
        lines,
        truncated: false,
    }
}

fn console(pages: &[&str]) -> PageConsole {
    PageConsole::new("page", pages.iter().map(|page| (*page).to_owned()))
}

/// Posts one line of `text` as the page `page`.
fn write(console: &PageConsole, page: &str, text: &str) {
    let body = format!(r#"[{{"level":"info","message":"{text}"}}]"#);
    let answer = console.answer("POST", &format!("/__acacia/console/{page}"), body.as_bytes());
    assert_eq!(answer, Some(plain(204, "")));
}

fn lengths(output: &PageConsoleOutput) -> Vec<usize> {
    output.lines.iter().map(|line| line.message.len()).collect()
}

#[test]
fn a_page_loads_the_script_that_tells_which_page_it_is() {
    let bundle = bundle(&[]);
    let options = WebBundleServerOptions {
        index_suffix: PageConsole::SCRIPT_TAG.to_owned(),
        routes: Some(Arc::new(PageConsole::new("the \"page\"", [String::new()]))),
        ..Default::default()
    };
    let server = WebBundleServer::start(bundle.path(), options).unwrap();

    assert_eq!(
        get(server.address(), "/").text(),
        "player<script src=\"/__acacia/console.js\"></script>"
    );
    let script = get(server.address(), "/__acacia/console.js");
    assert_eq!(script.status(), 200);
    assert_eq!(script.header("Content-Type"), Some("text/javascript"));
    assert!(script.text().starts_with("(parameter => {"), "{}", script.text());
    assert!(
        script.text().ends_with("})(\"the \\\"page\\\"\");\n"),
        "{}",
        script.text()
    );
}

#[test]
fn the_lines_of_two_pages_are_told_apart_and_taken_once() {
    let bundle = bundle(&[]);
    let console = Arc::new(console(&["one", "a page/\u{e9}", ""]));
    let options = WebBundleServerOptions {
        routes: Some(Arc::clone(&console) as Arc<dyn WebBundleRoutes>),
        ..Default::default()
    };
    let server = WebBundleServer::start(bundle.path(), options).unwrap();
    for (page, body) in [
        (
            "one",
            r#"[{"level":"info","message":"first"},{"level":"warning","message":"second"}]"#,
        ),
        ("a%20page%2F%C3%A9", r#"[{"level":"error","message":"other\npage"}]"#),
        (
            "one",
            r#"[{"level":"error","message":""},{"level":"failure","message":"shown"}]"#,
        ),
        ("", r#"[{"level":"info","message":"unnamed"}]"#),
    ] {
        let answer = post(server.address(), &format!("/__acacia/console/{page}"), body.as_bytes());
        assert_eq!((answer.status(), answer.text()), (204, ""));
    }

    assert_eq!(
        console.take("one"),
        whole(vec![
            line(PageConsoleLevel::Info, "first"),
            line(PageConsoleLevel::Warning, "second"),
            line(PageConsoleLevel::Error, ""),
            line(PageConsoleLevel::Failure, "shown"),
        ])
    );
    assert_eq!(
        console.take("a page/\u{e9}"),
        whole(vec![line(PageConsoleLevel::Error, "other\npage")])
    );
    assert_eq!(console.take(""), whole(vec![line(PageConsoleLevel::Info, "unnamed")]));
    for page in ["one", "a page/\u{e9}", ""] {
        assert_eq!(console.take(page), PageConsoleOutput::default());
    }
}

#[test]
fn a_post_that_names_no_page_or_holds_no_lines_is_refused() {
    let console = console(&["one"]);
    let lines = br#"[{"level":"info","message":"text"}]"#;
    for page in ["", "two", "ONE", "one/", "%6", "%FF"] {
        let answer = console.answer("POST", &format!("/__acacia/console/{page}"), lines);
        assert_eq!(answer, Some(plain(400, "unknown page")), "{page}");
        assert_eq!(console.take(page), PageConsoleOutput::default());
    }
    for body in [
        "",
        "not json",
        r#"{"level":"info","message":"text"}"#,
        r#"[{"level":"info"}]"#,
        r#"[{"level":"info","message":"text"},{"level":"loud","message":"text"}]"#,
    ] {
        let answer = console.answer("POST", "/__acacia/console/one", body.as_bytes());
        assert_eq!(answer, Some(plain(400, "invalid console lines")), "{body}");
    }
    assert_eq!(console.take("one"), PageConsoleOutput::default());
}

#[test]
fn the_console_passes_on_every_other_request() {
    let console = console(&["one"]);
    for (method, path) in [
        ("HEAD", "/__acacia/console.js"),
        ("POST", "/__acacia/console.js"),
        ("GET", "/__acacia/console/one"),
        ("PUT", "/__acacia/console/one"),
        ("POST", "/__acacia/console"),
        ("GET", "/"),
    ] {
        assert_eq!(console.answer(method, path, b"[]"), None, "{method} {path}");
    }
}

#[test]
fn text_up_to_the_bound_is_kept_and_the_rest_is_dropped_until_it_is_taken() {
    let console = console(&["one", "two"]);
    let half = "x".repeat(MAX_WAITING_BYTES / 2);
    write(&console, "one", &half);
    write(&console, "one", &half);
    write(&console, "one", "");
    let full = console.take("one");
    assert_eq!(lengths(&full), [half.len(), half.len(), 0]);
    assert!(!full.truncated);

    // Taking has made room again, for one byte less than the last line needs.
    write(&console, "one", &half);
    write(&console, "one", &half[1..]);
    write(&console, "one", "yy");
    write(&console, "one", "z");
    write(&console, "two", "has room of its own");
    let truncated = console.take("one");
    assert_eq!(lengths(&truncated), [half.len(), half.len() - 1]);
    assert!(truncated.truncated);

    write(&console, "one", "after");
    assert_eq!(console.take("one"), whole(vec![line(PageConsoleLevel::Info, "after")]));
    assert_eq!(
        console.take("two"),
        whole(vec![line(PageConsoleLevel::Info, "has room of its own")])
    );
}

#[test]
fn lines_after_one_there_is_no_room_for_are_dropped_in_the_same_post() {
    let console = console(&["one"]);
    let long = "x".repeat(MAX_WAITING_BYTES);
    let body = format!(
        r#"[{{"level":"info","message":"kept"}},{{"level":"info","message":"{long}"}},
        {{"level":"info","message":"dropped"}}]"#
    );
    assert_eq!(
        console.answer("POST", "/__acacia/console/one", body.as_bytes()),
        Some(plain(204, ""))
    );
    let output = console.take("one");
    assert_eq!(output.lines, [line(PageConsoleLevel::Info, "kept")]);
    assert!(output.truncated);
}
