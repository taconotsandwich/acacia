//! Emitters for the script record's dispatch and access tables: lifecycle
//! callback probes, declared-access axes and layout claims.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::parse::ScriptInput;

/// The eleven probe callsites, in `Callback::ALL` order, one per lifecycle
/// trait.
/// Each resolves to `Some(thunk)` or `None` by autoref specialization at the
/// concrete type - the `None` arm never names the trait method. Returns the
/// probe traits' imports and the callsites, in that order.
pub(super) fn callback_slots(ident: &syn::Ident) -> (TokenStream, TokenStream) {
    let callbacks = [
        ("Awake", "awake_slot"),
        ("OnEnable", "on_enable_slot"),
        ("Start", "start_slot"),
        ("Update", "update_slot"),
        ("FixedUpdate", "fixed_update_slot"),
        ("LateUpdate", "late_update_slot"),
        ("OnDisable", "on_disable_slot"),
        ("OnDestroy", "on_destroy_slot"),
        ("OnApplicationQuit", "on_application_quit_slot"),
        (
            "OnApplicationFocusGained",
            "on_application_focus_gained_slot",
        ),
        ("OnApplicationFocusLost", "on_application_focus_lost_slot"),
    ];
    let methods: Vec<syn::Ident> = callbacks
        .iter()
        .map(|(_, method)| format_ident!("{method}"))
        .collect();
    // Both arms of each probe pair, since method syntax only sees a trait that
    // is in scope. Imported *anonymously*: a named import would bind twenty-two
    // `__private` names in the builder body, and those bindings shadow the
    // enclosing module - including the script's own type, which the callsites
    // below name.
    let probe_traits: Vec<syn::Ident> = callbacks
        .iter()
        .flat_map(|(callback, _)| {
            [
                format_ident!("{callback}Slot"),
                format_ident!("{callback}SlotFallback"),
            ]
        })
        .collect();
    let imports = quote! {
        #( use ::acacia_script_rs::__private::#probe_traits as _; )*
    };
    // The receiver is a `&Probe<_>`, not a value: the by-`&self` impl on
    // `Probe<T>` (gated on the trait) is then one autoref away and the
    // unconditional impl on `&Probe<T>` two, so method resolution prefers the
    // gated one when the trait is implemented and silently discards it (rather
    // than erroring on the unmet bound) when it is not - leaving the fallback.
    let slots = quote! {
        #(
            (&::acacia_script_rs::__private::Probe::<#ident>(
                ::core::marker::PhantomData,
            ))
            .#methods()
        ),*
    };
    (imports, slots)
}

/// Build one declared-access axis: a backing `static [AccessName; N]` (empty
/// axes emit no static) and the `AccessList` expression the builder passes in.
pub(super) fn access_axis(name: &str, names: &[String]) -> (TokenStream, TokenStream) {
    if names.is_empty() {
        return (
            quote!(),
            quote!(::acacia_script_rs::__private::EMPTY_ACCESS),
        );
    }
    let array = format_ident!("{name}");
    let count = names.len();
    let entries = names
        .iter()
        .map(|n| quote!(::acacia_script_rs::__private::access_name(#n)));
    let decl = quote! {
        static #array: [::acacia_script_rs::__private::AccessName; #count] = [ #(#entries),* ];
    };
    let expr = quote!(::acacia_script_rs::__private::access_list(&#array));
    (decl, expr)
}

/// Build the layout-claim table: one `LayoutClaim` per resource/event access
/// entry, sized and aligned from the written path *in this compilation graph*,
/// so the host can compare against its own layout at access resolution. The
/// component axes carry no claims - a declared component name may be a sibling
/// script's *name*, which is not a resolvable type path from the script's
/// crate. Returns the backing static (empty when there are no claims) and the
/// record-mutation statements for the builder.
pub(super) fn layout_claims(input: &ScriptInput) -> (TokenStream, TokenStream) {
    let axes = [
        (
            &input.access.resource_reads,
            quote!(CLAIM_AXIS_RESOURCE_READ),
        ),
        (
            &input.access.resource_writes,
            quote!(CLAIM_AXIS_RESOURCE_WRITE),
        ),
        (&input.access.event_reads, quote!(CLAIM_AXIS_EVENT_READ)),
    ];
    let entries: Vec<TokenStream> = axes
        .iter()
        .flat_map(|(list, axis)| {
            list.iter().map(move |claimed| {
                let name = &claimed.name;
                let path = &claimed.path;
                quote! {
                    ::acacia_script_rs::__private::layout_claim::<#path>(
                        #name,
                        ::acacia_script_rs::__private::#axis,
                    )
                }
            })
        })
        .collect();
    if entries.is_empty() {
        return (quote!(), quote!());
    }
    let count = entries.len();
    let decl = quote! {
        static __ACACIA_CLAIMS: [::acacia_script_rs::__private::LayoutClaim; #count] =
            [ #(#entries),* ];
    };
    let assign = quote! {
        __acacia_record.layout_claims = &__ACACIA_CLAIMS;
    };
    (decl, assign)
}
