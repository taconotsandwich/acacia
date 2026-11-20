use super::*;
use quote::ToTokens;

#[test]
fn native_exports_keep_the_function_and_emit_the_linker_directive() {
    let input = quote! {
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn acacia_probe(value: u32) -> u32 { value + 1 }
    };
    let original: ItemFn = syn::parse2(input.clone()).unwrap();
    let output = expand(input).unwrap();
    let function: ItemFn = syn::parse2(output).unwrap();
    assert_eq!(
        function.sig.to_token_stream().to_string(),
        original.sig.to_token_stream().to_string()
    );
    assert_eq!(function.sig.abi.unwrap().name.unwrap().value(), "C");
    assert!(
        function
            .attrs
            .iter()
            .any(|attr| attr.to_token_stream().to_string().contains("no_mangle"))
    );
    let directive = function.block.stmts[0].to_token_stream().to_string();
    assert!(directive.contains(".drectve"));
    assert!(directive.contains(" /EXPORT:acacia_probe "));
    assert_eq!(
        function.block.stmts[1].to_token_stream().to_string(),
        "value + 1"
    );
}

#[test]
fn functions_outside_the_acacia_abi_remain_unchanged() {
    let input = quote!(
        pub extern "C" fn other_probe() -> u32 {
            42
        }
    );
    assert_eq!(
        expand(input.clone()).unwrap().to_string(),
        input.to_string()
    );
}
