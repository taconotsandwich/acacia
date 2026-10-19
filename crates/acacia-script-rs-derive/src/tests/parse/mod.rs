use super::*;
use quote::quote;

#[test]
fn replication_requires_a_script_and_a_known_policy() {
    assert!(DataInput::parse(
        TokenStream::new(),
        quote! {
            struct Asset { #[replicated] health: i32 }
        }
    )
    .is_err());
    for marker in [
        quote!(#[replicated(unknown)]),
        quote!(#[replicated(interpolate, interpolate)]),
        quote!(#[replicated(predict, predict)]),
        quote!(#[replicated] #[replicated]),
    ] {
        assert!(ScriptInput::parse(
            TokenStream::new(),
            quote! {
                struct Player { #marker health: i32 }
            }
        )
        .is_err());
    }
}

#[test]
fn reserved_script_metadata_field_is_rejected() {
    let result = ScriptInput::parse(
        TokenStream::new(),
        quote! {
            struct BadScript {
                #[field]
                __acacia: bool,
            }
        },
    );
    let error = match result {
        Err(error) => error,
        Ok(_) => panic!("reserved metadata field must fail"),
    };

    assert!(error.to_string().contains("reserved `__acacia`"));
}

#[test]
fn data_arguments_are_rejected() {
    for attr in [
        quote!(access(read(Position))),
        quote!(execution_order(1)),
        quote!(unknown),
    ] {
        let result = DataInput::parse(
            attr,
            quote!(
                struct Asset;
            ),
        );
        let error = match result {
            Err(error) => error,
            Ok(_) => panic!("#[data] arguments must fail"),
        };
        assert_eq!(
            error.to_string(),
            "#[data] takes no arguments: a data type declares no access and runs in no stage"
        );
    }
}

#[test]
fn generic_data_type_reports_a_data_specific_reason() {
    let result = DataInput::parse(
        TokenStream::new(),
        quote!(
            struct Asset<T>(T);
        ),
    );
    let error = match result {
        Err(error) => error,
        Ok(_) => panic!("generic #[data] must fail"),
    };

    assert!(error.to_string().contains("#[data]"));
    assert!(error.to_string().contains("one concrete layout"));
    assert!(!error.to_string().contains("blob column"));
}

#[test]
fn script_menu_arguments_parse() {
    let script = |attr: TokenStream| {
        ScriptInput::parse(
            attr,
            quote!(
                struct Health;
            ),
        )
    };

    let placed = script(quote!(menu = "Gameplay/Health", menu_order = -10)).unwrap();
    assert_eq!(
        placed
            .presentation
            .menu
            .as_ref()
            .map(syn::LitStr::value)
            .as_deref(),
        Some("Gameplay/Health")
    );
    assert_eq!(placed.presentation.menu_order, -10);
    assert!(!placed.presentation.hide_in_menu);

    let hidden = script(quote!(hide_in_menu, execution_order(2))).unwrap();
    assert!(hidden.presentation.hide_in_menu);
    assert!(hidden.presentation.menu.is_none());
    assert_eq!(hidden.execution_order, 2);

    let unplaced = script(TokenStream::new()).unwrap();
    assert!(unplaced.presentation.menu.is_none());
    assert_eq!(unplaced.presentation.menu_order, 0);
    assert!(!unplaced.presentation.hide_in_menu);

    for (attr, message) in [
        (
            quote!(menu = "Gameplay/Health", hide_in_menu),
            "cannot also name a `menu` path",
        ),
        (
            quote!(menu = "Gameplay//Health"),
            "segment must be nonempty",
        ),
        (quote!(menu = "Gameplay/"), "segment must be nonempty"),
        (quote!(menu = ""), "segment must be nonempty"),
        (quote!(menu = "Gameplay/ Health"), "must not start or end"),
        (quote!(menu = Health), "`menu` takes a string"),
        (quote!(menu = "A", menu = "B"), "duplicate `menu`"),
        (
            quote!(menu_order = "first"),
            "`menu_order` takes one integer",
        ),
        (
            quote!(menu_order = 1, menu_order = 2),
            "duplicate `menu_order`",
        ),
        (
            quote!(hide_in_menu, hide_in_menu),
            "duplicate `hide_in_menu`",
        ),
        (quote!(hide_in_menu = true), "unknown `#[script]` argument"),
    ] {
        let error = match script(attr.clone()) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("`{attr}` must fail"),
        };
        assert!(error.contains(message), "`{attr}`: {error}");
    }
}

#[test]
fn script_help_url_and_icon_parse() {
    let script = |attr: TokenStream| {
        ScriptInput::parse(
            attr,
            quote!(
                struct Health;
            ),
        )
    };
    let text = |text: &Option<syn::LitStr>| text.as_ref().map(syn::LitStr::value);

    let shown = script(quote!(
        help_url = "https://docs.example.com/health#top",
        icon = "assets/icons/health.png",
        menu = "Gameplay/Health"
    ))
    .unwrap();
    assert_eq!(
        text(&shown.presentation.help_url).as_deref(),
        Some("https://docs.example.com/health#top")
    );
    assert_eq!(
        text(&shown.presentation.icon).as_deref(),
        Some("assets/icons/health.png")
    );
    let plain = script(TokenStream::new()).unwrap();
    assert!(plain.presentation.help_url.is_none() && plain.presentation.icon.is_none());

    for (attr, message) in [
        (
            quote!(help_url = "docs/health"),
            "absolute http:// or https://",
        ),
        (
            quote!(help_url = "ftp://example.com/health"),
            "absolute http://",
        ),
        (quote!(help_url = "https:///health"), "with a host"),
        (
            quote!(help_url = "https://example.com/a b"),
            "no whitespace",
        ),
        (quote!(help_url = 3), "`help_url` takes a string"),
        (
            quote!(
                help_url = "https://a.example",
                help_url = "https://b.example"
            ),
            "duplicate `help_url`",
        ),
        (quote!(icon = "icons/health.png"), "must start with assets/"),
        (
            quote!(icon = "Assets/icons/health.png"),
            "must start with assets/",
        ),
        (
            quote!(icon = "assets/../secret.png"),
            "without empty, . or ..",
        ),
        (quote!(icon = "assets/"), "without empty, . or .."),
        (
            quote!(icon = "assets\\icons\\health.png"),
            "forward slashes",
        ),
        (quote!(icon = " assets/icons/health.png"), "padding"),
        (quote!(icon = health), "`icon` takes a string"),
        (
            quote!(icon = "assets/a.png", icon = "assets/b.png"),
            "duplicate `icon`",
        ),
    ] {
        let error = match script(attr.clone()) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("`{attr}` must fail"),
        };
        assert!(error.contains(message), "`{attr}`: {error}");
    }
}

#[test]
fn script_selection_base_parses() {
    let script = |attr: TokenStream| {
        ScriptInput::parse(
            attr,
            quote!(
                struct Cart;
            ),
        )
    };

    let base = script(quote!(selection_base, menu = "Vehicles/Cart")).unwrap();
    assert!(base.presentation.selection_base);
    assert!(
        !script(TokenStream::new())
            .unwrap()
            .presentation
            .selection_base
    );

    for (attr, message) in [
        (
            quote!(selection_base, selection_base),
            "duplicate `selection_base`",
        ),
        (
            quote!(selection_base = true),
            "unknown `#[script]` argument",
        ),
    ] {
        let error = match script(attr.clone()) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("`{attr}` must fail"),
        };
        assert!(error.contains(message), "`{attr}`: {error}");
    }
}

#[test]
fn script_requires_parses() {
    let script = |attr: TokenStream| {
        ScriptInput::parse(
            attr,
            quote!(
                struct Health;
            ),
        )
    };

    let requiring = script(quote!(requires(Armor, game::Stamina), menu_order = 1)).unwrap();
    let names = requiring
        .requires
        .iter()
        .map(|path| path.to_token_stream().to_string())
        .collect::<Vec<_>>();
    assert_eq!(names, ["Armor", "game :: Stamina"]);
    assert!(script(TokenStream::new()).unwrap().requires.is_empty());

    for (attr, message) in [
        (quote!(requires()), "names one or more"),
        (quote!(requires(Armor, Armor)), "names `Armor` twice"),
        (
            quote!(requires(Armor), requires(Stamina)),
            "duplicate `requires`",
        ),
        (quote!(requires = Armor), "unknown `#[script]` argument"),
        (quote!(requires("Armor")), "expected identifier"),
    ] {
        let error = match script(attr.clone()) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("`{attr}` must fail"),
        };
        assert!(error.contains(message), "`{attr}`: {error}");
    }
}
