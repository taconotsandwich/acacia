use super::*;

fn former_names(attributes: TokenStream) -> syn::Result<Vec<String>> {
    ScriptInput::parse(quote!(execution_order(2)), quote!(#attributes struct Walker;))
        .map(|input| input.former_names.iter().map(syn::LitStr::value).collect())
}

#[test]
fn script_former_names_parse() {
    assert_eq!(
        former_names(quote!(#[formerly_named("game::Mover", "old_game::Walker")])).unwrap(),
        ["game::Mover", "old_game::Walker"]
    );
    assert!(former_names(TokenStream::new()).unwrap().is_empty());

    for (args, message) in [
        (quote!(#[formerly_named]), "takes string literals"),
        (quote!(#[formerly_named = "game::Mover"]), "takes string literals"),
        (quote!(#[formerly_named()]), "takes string literals"),
        (quote!(#[formerly_named("")]), "must not be empty"),
        (
            quote!(#[formerly_named("game::Mover", "game::Mover")]),
            "repeats \"game::Mover\"",
        ),
        (
            quote!(#[formerly_named("game::Mover")] #[formerly_named("game::Runner")]),
            "duplicate `formerly_named`",
        ),
        (quote!(#[formerly_named("Mover")]), "not a `<crate>::<Type>` name"),
        (quote!(#[formerly_named("Game.Mover")]), "not a `<crate>::<Type>` name"),
        (
            quote!(#[formerly_named("game::actors::Mover")]),
            "not a `<crate>::<Type>` name",
        ),
    ] {
        let error = match former_names(args.clone()) {
            Err(error) => error.to_string(),
            Ok(_) => panic!("`{args}` must fail"),
        };
        assert!(error.contains(message), "`{args}`: {error}");
    }
}

#[test]
fn former_names_are_an_attribute_of_their_own() {
    let refused = |error: syn::Result<()>| error.expect_err("must fail").to_string();
    let argument = ScriptInput::parse(
        quote!(formerly_named("game::Mover")),
        quote!(
            struct Walker;
        ),
    );
    assert!(refused(argument.map(|_| ())).contains("unknown `#[script]` argument"));
    let data = DataInput::parse(
        TokenStream::new(),
        quote!(
            #[formerly_named("game::Old")]
            struct Stats {
                #[field]
                hp: i32,
            }
        ),
    );
    assert!(refused(data.map(|_| ())).contains("requires #[script] or #[serializable]"));
}
