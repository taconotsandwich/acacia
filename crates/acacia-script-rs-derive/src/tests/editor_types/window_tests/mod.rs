use super::editor_window;
use quote::quote;

#[test]
fn invalid_window_declarations_report_compile_errors() {
    for args in [
        quote!(),
        quote!(id = " "),
        quote!(id = "acme.palette", dock = "Unknown"),
        quote!(id = "acme.palette", instances = "Unlimited"),
        quote!(id = "acme.palette", id = "other"),
        quote!(id = "acme.palette", opens = ["PaletteData"]),
        quote!(id = "acme.palette", opens = [("PaletteData", "acaciadata")]),
        quote!(id = "acme.palette", opens = [(" ", "acaciadata", 0)]),
        quote!(
            id = "acme.palette",
            opens = [("PaletteData", ".acaciadata", 0)]
        ),
        quote!(id = "acme.palette", opens = [], opens = []),
        quote!(id = "acme.palette", fields = []),
    ] {
        let output = editor_window(
            args,
            quote!(
                struct Palette;
            ),
        )
        .to_string();
        assert!(output.contains("compile_error"), "{output}");
    }
    let output = editor_window(
        quote!(id = "acme.palette"),
        quote!(
            struct Palette<T>(T);
        ),
    )
    .to_string();
    assert!(output.contains("must not be generic"), "{output}");
}
