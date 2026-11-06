use syn::buffer::Cursor;

/// Only fixed, unmodified parameter lists prove a method's explicit arity.
pub(in super::super) fn arity(signature: &syn::Signature) -> Option<usize> {
    if signature.variadic.is_some()
        || signature.inputs.iter().any(|argument| match argument {
            syn::FnArg::Receiver(value) => !value.attrs.is_empty(),
            syn::FnArg::Typed(value) => !value.attrs.is_empty(),
        })
    {
        return None;
    }
    Some(signature.inputs.len() - usize::from(signature.receiver().is_some()))
}

/// Macro tokens prove zero arguments only for an actual empty `()` group.
/// Nonempty or unsupported syntax retains the old method-name union.
pub(super) fn empty_arguments(cursor: Cursor<'_>) -> Option<usize> {
    let (token, _) = cursor.token_tree()?;
    let tuple: syn::ExprTuple = syn::parse2(std::iter::once(token).collect()).ok()?;
    (tuple.attrs.is_empty() && tuple.elems.is_empty()).then_some(0)
}
