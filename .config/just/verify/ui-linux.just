# Linux KDE GUI preflight
[group("ui-linux"), group("linux")]
[metadata("id=ui-linux.preflight", "timeout=2700", "host=linux-x86_64", "probe=linux-kde-gui", "resource=ui-session", "kind=libtest")]
ui-linux-preflight:
    env -u CARGO_BUILD_TARGET cargo test -p acacia-dev-probe --bin acacia-dev-probe tests::linux_ui_preflight -- --ignored --exact
