use super::*;

#[test]
fn unsupported_rpc_handlers_fail_during_generation() {
    for method in [
        "async fn call(&mut self, ctx: &mut ScriptCtx) {}",
        "fn call(ctx: &mut ScriptCtx) {}",
        "fn call(&self, ctx: &mut ScriptCtx) {}",
        "fn call(&mut self, ctx: &ScriptCtx) {}",
        "fn call(&mut self, ctx: &mut ScriptCtx) -> u64 { 1 }",
        "fn call<T>(&mut self, ctx: &mut ScriptCtx, value: T) {}",
        "fn call(&mut self, ctx: &mut ScriptCtx, value: &str) {}",
    ] {
        let source = format!("impl Actor {{ #[server_rpc] {method} }}");
        let parsed = syn::parse_str::<ItemImpl>(&source).unwrap();
        let error = expand(parsed).err();
        assert!(error.is_some(), "accepted unsupported RPC: {source}");
    }
}

#[test]
fn invalid_routing_policy_is_rejected_at_the_handler() {
    let input = syn::parse_quote! {
        impl Actor {
            #[client_rpc(target = "unknown")]
            fn call(&mut self, ctx: &mut ScriptCtx) {}
        }
    };
    let error = expand(input).unwrap_err();
    assert!(error.to_string().contains("target must be"));
}

#[test]
fn arguments_are_named_by_their_net_wire_impl_not_their_name() {
    let input = syn::parse_quote! {
        impl Actor {
            #[server_rpc]
            fn call(&mut self, ctx: &mut ScriptCtx, at: Vec2, count: u32) {}
        }
    };
    let expanded = expand(input).unwrap().to_string();
    for argument in ["Vec2", "u32"] {
        let shape =
            format!("< {argument} as :: acacia_net :: rpc :: wire :: NetWire > :: shape ()");
        assert!(expanded.contains(&shape), "{shape}: {expanded}");
    }
    assert!(!expanded.contains("vector2"), "{expanded}");
}
