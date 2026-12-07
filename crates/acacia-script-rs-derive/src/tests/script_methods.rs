use super::*;
use quote::quote;

#[test]
fn script_methods_accept_valid_methods_and_reject_non_rust_abi() {
    let valid = expand(
        quote!(),
        quote!(
            impl Hero {
                fn ping(&self) {}
            }
        ),
    )
    .to_string();
    assert!(!valid.contains("compile_error"), "{valid}");
    assert!(valid.contains("\"ping\""), "{valid}");

    let non_rust_abi = expand(
        quote!(),
        quote!(
            impl Hero {
                extern "C" fn ping(&self) {}
            }
        ),
    )
    .to_string();
    assert!(non_rust_abi.contains("compile_error"), "{non_rust_abi}");
}
