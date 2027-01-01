use crate::paths::ZONE;
use proc_macro2::TokenStream;
use quote::quote;
use syn::spanned::Spanned;
use syn::{Data, DeriveInput, Expr, Fields, GenericArgument, Ident, LitStr, PathArguments, Type};

pub fn expand(input: DeriveInput) -> syn::Result<TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new(
            input.generics.span(),
            "ZoneOverride needs a concrete struct",
        ));
    }
    let mut type_name = None;
    let mut mode = None;
    for attr in input.attrs.iter().filter(|a| a.path().is_ident("zone_override")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("type_name") {
                type_name = Some(meta.value()?.parse::<LitStr>()?);
            } else if meta.path.is_ident("resolve_mode") {
                mode = Some(meta.value()?.parse::<Ident>()?);
            } else {
                return Err(meta.error("expected type_name or resolve_mode"));
            }
            Ok(())
        })?;
    }
    let type_name =
        type_name.ok_or_else(|| syn::Error::new(input.span(), "ZoneOverride requires an explicit type_name"))?;
    if type_name.value().trim().is_empty() {
        return Err(syn::Error::new(type_name.span(), "type_name must not be empty"));
    }
    let mode = mode.ok_or_else(|| syn::Error::new(input.span(), "ZoneOverride requires resolve_mode"))?;
    if mode != "Ordered" && mode != "Normalized" {
        return Err(syn::Error::new(mode.span(), "expected Ordered or Normalized"));
    }
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new(input.span(), "ZoneOverride requires a struct"));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new(input.span(), "ZoneOverride requires named fields"));
    };
    let mut needs_default = false;
    let mut schemas = Vec::new();
    let mut encoders = Vec::new();
    let mut decoders = Vec::new();
    for (field_index, field) in fields.named.iter().enumerate() {
        let ident = field.ident.as_ref().expect("named field");
        let name = ident.to_string().trim_start_matches("r#").to_owned();
        let Type::Path(path) = &field.ty else {
            return Err(syn::Error::new(field.span(), "expected SettingOverride<T>"));
        };
        let segment = path.path.segments.last().expect("type path");
        let PathArguments::AngleBracketed(arguments) = &segment.arguments else {
            return Err(syn::Error::new(field.span(), "expected SettingOverride<T>"));
        };
        if segment.ident != "SettingOverride" || arguments.args.len() != 1 {
            return Err(syn::Error::new(field.span(), "expected SettingOverride<T>"));
        }
        let Some(GenericArgument::Type(Type::Path(value_path))) = arguments.args.first() else {
            return Err(syn::Error::new(field.span(), "expected a closed field kind"));
        };
        let value_type = &value_path.path.segments.last().expect("value path").ident;
        let mut blend = None;
        let mut label = LitStr::new(&name, ident.span());
        let mut units = LitStr::new("", ident.span());
        let mut range = None::<Expr>;
        let mut enum_values = None::<Expr>;
        let mut asset_type = None::<LitStr>;
        let mut name_scope = None::<LitStr>;
        let mut former_names = None::<Expr>;
        for attr in field.attrs.iter().filter(|a| a.path().is_ident("zone_field")) {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("blend") {
                    blend = Some(meta.value()?.parse::<Ident>()?);
                } else if meta.path.is_ident("label") {
                    label = meta.value()?.parse()?;
                } else if meta.path.is_ident("units") {
                    units = meta.value()?.parse()?;
                } else if meta.path.is_ident("range") {
                    range = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("enum_values") {
                    enum_values = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("asset_type") {
                    asset_type = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("name_scope") {
                    name_scope = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("former_names") {
                    former_names = Some(meta.value()?.parse()?);
                } else {
                    return Err(meta.error("unsupported zone field metadata"));
                }
                Ok(())
            })?;
        }
        let kind_name = match value_type.to_string().as_str() {
            "bool" => "Bool",
            "i32" => {
                if enum_values.is_some() {
                    "Enum"
                } else {
                    "I32"
                }
            }
            "u32" => "U32",
            "f32" => "F32",
            "Vector2" => "Vec2",
            "Vector3" => "Vec3",
            "Vector4" => "Vec4",
            "Color" => "Color",
            "String" => "NameReference",
            "AssetId" => "AssetReference",
            _ => {
                if enum_values.is_none() {
                    return Err(syn::Error::new(
                        value_path.span(),
                        "unsupported zone field type; use a built-in field type or provide enum_values",
                    ));
                }
                "Enum"
            }
        };
        if enum_values.is_some() && kind_name != "Enum" {
            return Err(syn::Error::new(
                field.span(),
                "enum_values is only supported on i32 or enum fields",
            ));
        }
        let kind = Ident::new(kind_name, value_type.span());
        let floating = matches!(kind_name, "F32" | "Vec2" | "Vec3" | "Vec4" | "Color");
        let blend = blend.ok_or_else(|| syn::Error::new(field.span(), "zone_field requires blend = Lerp or Step"))?;
        if blend != "Lerp" && blend != "Step" || blend == "Lerp" && !floating {
            return Err(syn::Error::new(
                blend.span(),
                "Lerp requires a floating field; discrete fields require Step",
            ));
        }
        if (kind_name == "NameReference") != name_scope.is_some() {
            return Err(syn::Error::new(
                field.span(),
                "NameReference requires name_scope, and only NameReference accepts it",
            ));
        }
        if (kind_name == "AssetReference") != asset_type.is_some() || (kind_name == "Enum") != enum_values.is_some() {
            return Err(syn::Error::new(
                field.span(),
                "AssetReference requires asset_type and Enum requires enum_values",
            ));
        }
        let range = range.map_or_else(|| quote!(None), |value| quote!(Some(#value)));
        let enum_values = enum_values.map_or_else(|| quote!(Vec::new()), |value| quote!(#value));
        let asset_type = asset_type.map_or_else(|| quote!(None), |value| quote!(Some(#value.into())));
        let name_scope = name_scope.map_or_else(|| quote!(None), |value| quote!(Some(#value.into())));
        let former_names = former_names.map_or_else(
            || quote!(#ZONE::Vec::new()),
            |value| quote!(#value.into_iter().map(::std::string::String::from).collect()),
        );
        let default = match kind_name {
            "AssetReference" => quote!(#ZONE::AssetId::NIL),
            "Enum" => {
                needs_default = true;
                quote!(default.#ident.value.into())
            }
            _ => {
                needs_default = true;
                quote!(default.#ident.value)
            }
        };
        schemas.push(quote! {
            #ZONE::SettingField {
                name: #name.into(),
                value_kind: #ZONE::SettingValueKind::#kind,
                default_value: #ZONE::SettingValue::#kind(#default),
                blend: #ZONE::SettingBlend::#blend,
                label: #label.into(),
                units: #units.into(),
                range: #range,
                enum_values: #enum_values,
                asset_type: #asset_type,
                name_scope: #name_scope,
                former_names: #former_names,
            }
        });
        let encoded = match kind_name {
            "Enum" => quote!(self.#ident.value.clone().into()),
            "NameReference" => quote!(self.#ident.value.clone()),
            _ => quote!(self.#ident.value),
        };
        encoders.push(quote!(#ZONE::SettingOverride { overrides: self.#ident.overrides,
            value: #ZONE::SettingValue::#kind(#encoded) }));
        let index = syn::Index::from(field_index);
        let decoded = if kind_name == "Enum" {
            quote! {
                match &field.value {
                    #ZONE::SettingValue::Enum(value) => <#value_path>::try_from(*value).map_err(|_| {
                        #ZONE::ZoneError {
                            code: #ZONE::ZoneErrorCode::InvalidValue,
                            message: "enum value differs from codec".into(),
                            source: None,
                            profile: None,
                            type_name: Some(#type_name.into()),
                            field: Some(#name.into()),
                        }
                    })?,
                    _ => return Err(#ZONE::ZoneError {
                        code: #ZONE::ZoneErrorCode::InvalidValue,
                        message: "field value kind differs from codec".into(),
                        source: None,
                        profile: None,
                        type_name: Some(#type_name.into()),
                        field: Some(#name.into()),
                    }),
                }
            }
        } else {
            let extract = if kind_name == "NameReference" {
                quote!(value.clone())
            } else {
                quote!(*value)
            };
            quote! {
                match &field.value {
                    #ZONE::SettingValue::#kind(value) => #extract,
                    _ => return Err(#ZONE::ZoneError {
                        code: #ZONE::ZoneErrorCode::InvalidValue,
                        message: "field value kind differs from codec".into(),
                        source: None,
                        profile: None,
                        type_name: Some(#type_name.into()),
                        field: Some(#name.into()),
                    }),
                }
            }
        };
        decoders.push(quote! {
            #ident: {
                let field = &values[#index];
                #ZONE::SettingOverride { overrides: field.overrides, value: #decoded }
            }
        });
    }
    let ident = &input.ident;
    let default_init = needs_default.then(|| quote!(let default = <#ident as ::core::default::Default>::default();));
    Ok(quote! {
        const _: () = {
            static SCHEMA: #ZONE::OnceLock<#ZONE::CachedZoneSchema> =
                #ZONE::OnceLock::new();

            #[inline]
            fn cached_schema() -> &'static #ZONE::CachedZoneSchema {
                SCHEMA.get_or_init(|| {
                    #default_init
                    #ZONE::cache_zone_schema(#ZONE::SettingSchema {
                        type_name: #type_name.into(),
                        fields: vec![#(#schemas),*],
                    })
                })
            }

            impl #ZONE::ZoneOverride for #ident {
                fn schema() -> #ZONE::SettingSchema {
                    cached_schema().schema.as_ref().clone()
                }
                fn resolve_mode() -> #ZONE::ZoneResolveMode {
                    #ZONE::ZoneResolveMode::#mode
                }
                fn encode_fields(&self) -> Result<#ZONE::SettingBlock, #ZONE::ZoneError> {
                    #ZONE::encode_derived_block(cached_schema(), vec![#(#encoders),*])
                }
                fn decode_fields(
                    block: &#ZONE::SettingBlock,
                ) -> Result<Self, #ZONE::ZoneError> {
                    let values = #ZONE::verify_derived_block(cached_schema(), block)?;
                    let _ = values;
                    Ok(Self { #(#decoders),* })
                }
            }

            #[cfg(not(target_arch = "wasm32"))]
            #[#ZONE::linkme::distributed_slice(#ZONE::NATIVE_ZONE_SCHEMAS)]
            #[linkme(crate = #ZONE::linkme)]
            static REGISTER: #ZONE::ZoneSchemaRecord = #ZONE::ZoneSchemaRecord {
                owner: env!("CARGO_PKG_NAME"),
                encode: #ZONE::schema_bytes::<#ident>,
            };
        };
    })
}
