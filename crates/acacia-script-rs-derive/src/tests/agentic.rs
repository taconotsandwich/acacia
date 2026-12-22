use super::*;
#[test]
fn unsupported_signatures_have_explicit_diagnostics() {
    for source in [
        quote!(
            unsafe fn call() {}
        ),
        quote!(
            fn call<T>(value: T) {}
        ),
        quote!(
            fn call(value: &str) {}
        ),
        quote!(
            fn call(&self) {}
        ),
    ] {
        assert!(tool(quote!("fixture.call"), source).is_err());
    }
    assert!(
        tool(
            quote!("fixture.call", kind = "unsafe"),
            quote!(
                fn call() {}
            )
        )
        .is_err()
    );
    assert!(
        schema(quote!(
            struct Generic<T> {
                value: T,
            }
        ))
        .is_err()
    );
}

#[test]
fn explicit_mutation_kind_expands_with_is_query_false() {
    let tokens = tool(
        quote!("fixture.mutate", kind = "mutation"),
        quote!(
            fn call() {}
        ),
    )
    .expect("explicit mutation kind")
    .to_string();
    assert!(tokens.contains("query : false"), "{tokens}");
    assert!(tokens.contains("RouteKind :: Mutation"), "{tokens}");
    assert!(tokens.contains("RouteScope :: Session"), "{tokens}");
    assert!(tokens.contains("agent : true"), "{tokens}");
}
