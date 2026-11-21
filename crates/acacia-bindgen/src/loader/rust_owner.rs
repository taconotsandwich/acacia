use super::{ApiModel, LoadError, TypeKind};

pub(super) fn validate(model: &ApiModel) -> Result<(), LoadError> {
    for ty in &model.types {
        let module = &ty.rust_module;
        if !module.is_empty()
            && (!module.starts_with(|c: char| c.is_ascii_lowercase())
                || !module
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_'))
        {
            return Err(LoadError::InvalidRustOwner {
                ty: ty.name.clone(),
                reason: "expected a Rust module identifier".into(),
            });
        }
        if ty.generate_ffi {
            for reference in ty
                .fields
                .iter()
                .map(|field| field.ty.as_str())
                .chain((ty.kind == TypeKind::Callback).then_some(ty.returns.as_str()))
            {
                let base = super::strip_pointer(reference);
                if let Some(dependency) = model.types.iter().find(|dependency| {
                    dependency.name == base
                        && !dependency.rust_module.is_empty()
                        && dependency.rust_module != *module
                }) {
                    return Err(LoadError::InvalidRustOwner {
                        ty: ty.name.clone(),
                        reason: format!(
                            "{reference} requires consumer module {}",
                            dependency.rust_module
                        ),
                    });
                }
            }
        }
    }
    for ty in model.types.iter().filter(|ty| !ty.rust_owner.is_empty()) {
        let fail = |reason: String| LoadError::InvalidRustOwner {
            ty: ty.name.clone(),
            reason,
        };
        let owner = &ty.rust_owner;
        if !owner.starts_with(|c: char| c.is_ascii_lowercase())
            || !owner
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            || RESERVED.split_ascii_whitespace().any(|word| word == owner)
        {
            return Err(fail("expected an external crate identifier".into()));
        }
        if !ty.generate_ffi || ty.kind == TypeKind::Primitive {
            return Err(fail("only generated ABI types can have an owner".into()));
        }
        for reference in ty
            .fields
            .iter()
            .map(|field| field.ty.as_str())
            .chain((ty.kind == TypeKind::Callback).then_some(ty.returns.as_str()))
        {
            let mut base = reference;
            loop {
                if let Some(inner) = base
                    .strip_prefix("*const ")
                    .or_else(|| base.strip_prefix("*mut "))
                {
                    base = inner;
                } else if let Some((inner, _)) = crate::type_size::parse_fixed_array(base) {
                    base = inner;
                } else {
                    break;
                }
            }
            if base == "void" {
                continue;
            }
            let dependency = model.types.iter().find(|candidate| candidate.name == base);
            if !dependency.is_some_and(|dependency| {
                dependency.kind == TypeKind::Primitive
                    || (dependency.generate_ffi && dependency.rust_owner == *owner)
            }) {
                return Err(fail(format!(
                    "{reference} must belong to {owner} or be primitive"
                )));
            }
        }
    }
    Ok(())
}

const RESERVED: &str = "as break const continue crate else enum extern false fn for if impl in let
    loop match mod move mut pub ref return self static struct super trait true type unsafe use where
    while async await dyn abstract become box do final macro override priv typeof unsized virtual yield
    try gen std core alloc";
