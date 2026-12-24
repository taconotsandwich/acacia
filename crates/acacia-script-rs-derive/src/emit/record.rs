//! Emitters for the script record's dispatch and access tables: lifecycle
//! callback probes, declared-access lists and layout claims.

use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::spanned::Spanned;

use crate::parse::ScriptInput;
use crate::paths::SCRIPT_API;

/// The fourteen probe callsites, in `Callback::ALL` order, one per lifecycle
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
        ("OnApplicationFocusGained", "on_application_focus_gained_slot"),
        ("OnApplicationFocusLost", "on_application_focus_lost_slot"),
        ("OnApplicationSuspended", "on_application_suspended_slot"),
        ("OnApplicationResumed", "on_application_resumed_slot"),
        ("OnLowMemory", "on_low_memory_slot"),
    ];
    let methods: Vec<syn::Ident> = callbacks.iter().map(|(_, method)| format_ident!("{method}")).collect();
    // Both arms of each probe pair, since method syntax only sees a trait that
    // is in scope. Imported *anonymously*: a named import would bind twenty-eight
    // `__private` names in the builder body, and those bindings shadow the
    // enclosing module - including the script's own type, which the callsites
    // below name.
    let probe_traits: Vec<syn::Ident> = callbacks
        .iter()
        .flat_map(|(callback, _)| [format_ident!("{callback}Slot"), format_ident!("{callback}SlotFallback")])
        .collect();
    let script_api = SCRIPT_API;
    let imports = quote! {
        #( use #script_api::#probe_traits as _; )*
    };
    // The receiver is a `&Probe<_>`, not a value: the by-`&self` impl on
    // `Probe<T>` (gated on the trait) is then one autoref away and the
    // unconditional impl on `&Probe<T>` two, so method resolution prefers the
    // gated one when the trait is implemented and silently discards it (rather
    // than erroring on the unmet bound) when it is not - leaving the fallback.
    let slots = quote! {
        #(
            (&#script_api::Probe::<#ident>(
                ::core::marker::PhantomData,
            ))
            .#methods()
        ),*
    };
    (imports, slots)
}

/// The declared-access tables: an `AccessDeclaration` of what the script
/// writes in `access(..)`, then one `static` per record list and one for the
/// layout claims, each sized and filled by that declaration once the call
/// types' claims are folded in. Returns the statics and the five list
/// expressions the builder passes to `make_record`, in record order.
pub(super) fn access_tables(input: &ScriptInput) -> (TokenStream, TokenStream) {
    let access = &input.access;
    let script_api = SCRIPT_API;
    let names = |list: &[String]| quote!(&[ #(#list),* ]);
    let claimed = |list: &[crate::parse::ClaimedName]| {
        let list: Vec<&String> = list.iter().map(|claimed| &claimed.name).collect();
        quote!(&[ #(#list),* ])
    };
    let lists = [
        names(&access.component_reads),
        names(&access.component_writes),
        claimed(&access.resource_reads),
        claimed(&access.resource_writes),
        claimed(&access.event_reads),
    ];
    let claims = written_claims(input);
    // A call type is named through its `CallAccess` impl, spanned at the type
    // so a type that is not a call type is reported where it is written.
    let call = |ty: &syn::Type, form: &str| {
        let form = format_ident!("{form}");
        quote_spanned!(ty.span()=> <#ty as #script_api::CallAccess>::#form)
    };
    let reads = access
        .call_reads
        .iter()
        .chain(&access.call_writes)
        .map(|ty| call(ty, "READ"));
    let writes = access.call_writes.iter().map(|ty| call(ty, "WRITE"));
    let axes = [
        ("__ACACIA_CR", "CLAIM_AXIS_COMPONENT_READ"),
        ("__ACACIA_CW", "CLAIM_AXIS_COMPONENT_WRITE"),
        ("__ACACIA_RR", "CLAIM_AXIS_RESOURCE_READ"),
        ("__ACACIA_RW", "CLAIM_AXIS_RESOURCE_WRITE"),
        ("__ACACIA_ER", "CLAIM_AXIS_EVENT_READ"),
    ];
    let statics = axes.iter().map(|(array, axis)| {
        let (array, axis) = (format_ident!("{array}"), format_ident!("{axis}"));
        quote! {
            static #array: [#script_api::AccessName;
                __ACACIA_ACCESS.list_len(#script_api::#axis)] =
                __ACACIA_ACCESS.list(#script_api::#axis);
        }
    });
    let lists_expr = axes.iter().map(|(array, _)| {
        let array = format_ident!("{array}");
        quote!(#script_api::access_list(&#array))
    });
    let decl = quote! {
        const __ACACIA_ACCESS: #script_api::AccessDeclaration = #script_api::AccessDeclaration {
            lists: [ #(#lists),* ],
            claims: &[ #(#claims),* ],
            reads: &[ #(#reads),* ],
            writes: &[ #(#writes),* ],
        };
        #(#statics)*
        static __ACACIA_CLAIMS: [#script_api::LayoutClaim; __ACACIA_ACCESS.claims_len()] =
            __ACACIA_ACCESS.claims();
    };
    (decl, quote!([ #(#lists_expr),* ]))
}

/// One `LayoutClaim` per written resource/event access entry, sized and
/// aligned from the written path *in this compilation graph*, so the host can
/// compare against its own layout at access resolution. The component axes
/// carry no written claims - a declared component name may be a sibling
/// script's *name*, which is not a resolvable type path from the script's
/// crate.
fn written_claims(input: &ScriptInput) -> Vec<TokenStream> {
    let axes = [
        (&input.access.resource_reads, quote!(CLAIM_AXIS_RESOURCE_READ)),
        (&input.access.resource_writes, quote!(CLAIM_AXIS_RESOURCE_WRITE)),
        (&input.access.event_reads, quote!(CLAIM_AXIS_EVENT_READ)),
    ];
    axes.iter()
        .flat_map(|(list, axis)| {
            list.iter().map(move |claimed| {
                let name = &claimed.name;
                let path = &claimed.path;
                quote! {
                    #SCRIPT_API::layout_claim::<#path>(
                        #name,
                        #SCRIPT_API::#axis,
                    )
                }
            })
        })
        .collect()
}
