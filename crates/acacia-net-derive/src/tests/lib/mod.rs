use super::*;

#[test]
fn version_attributes_are_rejected() {
    let message: DeriveInput = syn::parse_quote! {
        #[net_message(version = 99)]
        struct Message;
    };
    let replicated: DeriveInput = syn::parse_quote! {
        #[replicated(version = 99)]
        struct Component { value: u32 }
    };
    let rpc: DeriveInput = syn::parse_quote! {
        #[server_rpc(version = 99)]
        struct Request;
    };

    assert!(parse_wire_attrs(&message, "net_message", true).is_err());
    assert!(parse_wire_attrs(&replicated, "replicated", false).is_err());
    assert!(parse_wire_attrs(&rpc, "server_rpc", true).is_err());
}
