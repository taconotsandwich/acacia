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
