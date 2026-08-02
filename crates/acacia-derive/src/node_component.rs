//! `#[derive(NodeComponent)]`: the component descriptor and both codecs,
//! generated from a struct's field list.

use proc_macro2::TokenStream;
use syn::{DeriveInput, Result};

mod attrs;
mod codegen;
mod naming;

pub fn expand(input: DeriveInput) -> Result<TokenStream> {
    let container = attrs::parse_container(&input)?;
    let fields = attrs::parse_fields(&input)?;
    Ok(codegen::emit(&input, &container, &fields))
}
