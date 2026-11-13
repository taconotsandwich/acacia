use super::*;
use quote::{ToTokens, quote};

#[test]
fn script_icon_accepts_a_typed_editor_name() {
    let script = ScriptInput::parse(
        quote!(icon = acacia_script_rs::EditorIcons::CAMERA),
        quote!(
            struct CameraScript;
        ),
    )
    .unwrap();
    assert_eq!(
        script
            .presentation
            .icon
            .unwrap()
            .to_token_stream()
            .to_string(),
        "acacia_script_rs :: EditorIcons :: CAMERA",
    );
}

#[test]
fn replication_requires_a_script_and_a_known_policy() {
    assert!(
        DataInput::parse(
            TokenStream::new(),
            quote! {
                struct Asset { #[replicated] health: i32 }
            }
        )
        .is_err()
    );
    for marker in [
        quote!(#[replicated(unknown)]),
        quote!(#[replicated(interpolate, interpolate)]),
        quote!(#[replicated(predict, predict)]),
        quote!(#[replicated] #[replicated]),
    ] {
        assert!(
            ScriptInput::parse(
                TokenStream::new(),
                quote! {
                    struct Player { #marker health: i32 }
                }
            )
            .is_err()
        );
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
        shown
            .presentation
            .icon
            .as_ref()
            .map(|icon| icon.to_token_stream().to_string())
            .as_deref(),
        Some("\"assets/icons/health.png\"")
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
        (quote!(icon = 42), "`icon` takes a string"),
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

#[test]
fn field_inspector_arguments_parse() {
    let fields = |marker: TokenStream| {
        ScriptInput::parse(
            TokenStream::new(),
            quote! {
                struct Fighter { #marker value: f32 }
            },
        )
        .map(|input| input.fields)
    };
    let summary = |attribute: &FieldAttr| match attribute {
        FieldAttr::Name(text) => format!("name {}", text.value()),
        FieldAttr::Order(order) => format!("order {order}"),
        FieldAttr::Tooltip(text) => format!("tooltip {}", text.value()),
        FieldAttr::Range { min, max } => format!("range {min} {max}"),
        FieldAttr::Group(label) => format!("group {}", label.value()),
        FieldAttr::EndGroup => "end_group".to_owned(),
        FieldAttr::Hide => "hide".to_owned(),
        FieldAttr::FilePath(filter) => {
            format!("file_path {:?}", filter.as_ref().map(syn::LitStr::value))
        }
        FieldAttr::FolderPath => "folder_path".to_owned(),
        FieldAttr::Bitmask(names) => format!(
            "bitmask {:?}",
            names.iter().map(syn::LitStr::value).collect::<Vec<_>>()
        ),
        FieldAttr::Inspector(inspector) => {
            let arguments = inspector.arguments.iter().map(|(name, value)| {
                let value = match value {
                    InspectorLit::Bool(value) => value.to_string(),
                    InspectorLit::Int(value) => format!("{value}i"),
                    InspectorLit::Float(value) => format!("{value}f"),
                    InspectorLit::Str(text) => format!("{:?}", text.value()),
                };
                format!(" {name}={value}")
            });
            format!(
                "inspector {}{}",
                inspector.ty.to_token_stream(),
                arguments.collect::<String>()
            )
        }
    };

    let parsed = fields(quote!(#[field(
        name = "Health",
        order = -2,
        tooltip = "Hit points.",
        range(-1, 12.5),
        group = "Stats",
        end_group,
        hide,
        file_path,
        folder_path,
        bitmask("Ground", "Water")
    )]))
    .unwrap();
    assert_eq!(
        parsed[0].attributes.iter().map(summary).collect::<Vec<_>>(),
        [
            "name Health",
            "order -2",
            "tooltip Hit points.",
            "range -1 12.5",
            "group Stats",
            "end_group",
            "hide",
            "file_path None",
            "folder_path",
            "bitmask [\"Ground\", \"Water\"]",
        ],
        "arguments keep the order they are written in"
    );
    let filtered = fields(quote!(#[field(file_path = "*.png", bitmask)])).unwrap();
    assert_eq!(
        filtered[0]
            .attributes
            .iter()
            .map(summary)
            .collect::<Vec<_>>(),
        ["file_path Some(\"*.png\")", "bitmask []"]
    );
    let inspected = fields(quote!(#[field(
        inspector = RangeSlider { max: 90.0, step: -0.5, notches: -3, label: "Arc", snap: true },
        inspector = Wide,
        inspector = attributes::Wide {},
        inspector = Reach { max: 5.0, ..Default::default() }
    )]))
    .unwrap();
    assert_eq!(
        inspected[0]
            .attributes
            .iter()
            .map(summary)
            .collect::<Vec<_>>(),
        [
            "inspector RangeSlider max=90f step=-0.5f notches=-3i label=\"Arc\" snap=true",
            "inspector Wide",
            "inspector attributes :: Wide",
            "inspector Reach max=5f",
        ],
        "each attribute type once, with the fields its literal gives"
    );
    let replicated = fields(quote!(#[replicated] #[field(tooltip = "Synced.")])).unwrap();
    assert!(replicated[0].replicated);
    assert_eq!(replicated[0].attributes.len(), 1);
    assert!(fields(quote!(#[field])).unwrap()[0].attributes.is_empty());

    for (marker, message) in [
        (
            quote!(#[field(rename = "speed")]),
            "unknown `#[field]` argument",
        ),
        (quote!(#[field(range = 1)]), "unknown `#[field]` argument"),
        (quote!(#[field(hide = true)]), "unknown `#[field]` argument"),
        (quote!(#[field = "speed"]), "takes its arguments in a list"),
        (quote!(#[field(name = 3)]), "`name` takes a string"),
        (quote!(#[field(tooltip = text)]), "`tooltip` takes a string"),
        (
            quote!(#[field(file_path = 3)]),
            "`file_path` takes a string",
        ),
        (
            quote!(#[field(order = "first")]),
            "`order` takes one integer",
        ),
        (
            quote!(#[field(range(1.0))]),
            "`range` takes two number literals",
        ),
        (
            quote!(#[field(range(low, high))]),
            "`range` takes two number literals",
        ),
        (quote!(#[field(range(2.0, 1.0))]), "must not exceed"),
        (quote!(#[field(range(0.0, 1e40))]), "finite 32-bit"),
        (
            quote!(#[field(bitmask(Ground))]),
            "`bitmask` takes string literals",
        ),
        (quote!(#[field(hide, hide)]), "duplicate `hide`"),
        (quote!(#[field(name = "A", name = "B")]), "duplicate `name`"),
        (
            quote!(#[field(range(0.0, 1.0), range(0.0, 2.0))]),
            "duplicate `range`",
        ),
        (quote!(#[field(hide)] #[field(hide)]), "duplicate `hide`"),
        (
            quote!(#[field(inspector = Slider(1.0))]),
            "`inspector` takes an `#[inspector_attribute]` type",
        ),
        (
            quote!(#[field(inspector = "Slider")]),
            "`inspector` takes an `#[inspector_attribute]` type",
        ),
        (
            quote!(#[field(inspector = Slider { max })]),
            "takes a bool, integer, float or string literal",
        ),
        (
            quote!(#[field(inspector = Slider { max: LIMIT })]),
            "takes a bool, integer, float or string literal",
        ),
        (
            quote!(#[field(inspector = Slider { snap: -true })]),
            "takes a bool, integer, float or string literal",
        ),
        (
            quote!(#[field(inspector = Slider { max: 1e999 })]),
            "must be finite",
        ),
        (
            quote!(#[field(inspector = Wide, inspector = Wide {})]),
            "`inspector` names `Wide` twice",
        ),
        (
            quote!(#[field(inspector = Wide)] #[field(inspector = Wide)]),
            "`inspector` names `Wide` twice",
        ),
    ] {
        let error = match fields(marker.clone()) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("`{marker}` must fail"),
        };
        assert!(error.contains(message), "`{marker}`: {error}");
    }
}

#[test]
fn field_former_names_parse() {
    let fields = |body: TokenStream| {
        ScriptInput::parse(TokenStream::new(), quote!(struct Fighter { #body }))
            .map(|input| input.fields)
    };
    let names = |field: &FieldSpec| {
        field
            .former_names
            .iter()
            .map(syn::LitStr::value)
            .collect::<Vec<_>>()
    };
    let renamed = fields(quote! {
        #[field(formerly_named("speed", "pace"), tooltip = "Run.")] velocity: f32,
        #[field] health: i32,
    })
    .unwrap();
    assert_eq!(names(&renamed[0]), ["speed", "pace"]);
    assert_eq!(
        renamed[0].attributes.len(),
        1,
        "other arguments still parse"
    );
    assert!(names(&renamed[1]).is_empty());

    for (body, message) in [
        (
            quote!(#[field(formerly_named)] a: f32),
            "takes string literals",
        ),
        (
            quote!(#[field(formerly_named = "b")] a: f32),
            "takes string literals",
        ),
        (
            quote!(#[field(formerly_named())] a: f32),
            "takes string literals",
        ),
        (
            quote!(#[field(formerly_named(b))] a: f32),
            "takes string literals",
        ),
        (
            quote!(#[field(formerly_named(""))] a: f32),
            "must not be empty",
        ),
        (
            quote!(#[field(formerly_named("b", "b"))] a: f32),
            "repeats \"b\"",
        ),
        (
            quote!(#[field(formerly_named("b"), formerly_named("c"))] a: f32),
            "duplicate `formerly_named`",
        ),
        (
            quote!(#[field(formerly_named("b"))] a: f32, #[field] b: f32),
            "already a field's own or former key",
        ),
        (
            quote!(#[field(formerly_named("c"))] a: f32, #[field(formerly_named("c"))] b: f32),
            "already a field's own or former key",
        ),
        (
            quote!(#[field(formerly_named("a"))] a: f32),
            "already a field's own or former key",
        ),
    ] {
        let error = match fields(body.clone()) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("`{body}` must fail"),
        };
        assert!(error.contains(message), "`{body}`: {error}");
    }
}

mod former_script_names;
