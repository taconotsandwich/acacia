//! The particle C ABI is frozen: its entry points and the repr(C) layout of
//! every struct they reach are pinned here, independent of how the header
//! emitter formats them. A difference is an ABI break for every managed and
//! native caller; update the snapshot only together with the acacia-vfx
//! `SPEC.md`.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use crate::loader::ApiModel;
use crate::schema::{TypeDef, TypeKind, parse_asset_ref};
use crate::type_size::{
    FieldSize, compute_struct_size, field_alignment, field_size, parse_fixed_array,
};

const PACKAGES: [&str; 2] = ["acacia-particles2d", "acacia-particles3d"];

#[test]
fn the_particle_abi_matches_its_snapshot() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&workspace).expect("load the API descriptors");
    insta::assert_snapshot!("particle_abi", render(&model));
}

fn render(model: &ApiModel) -> String {
    let mut functions: Vec<_> = model
        .functions
        .iter()
        .filter(|f| PACKAGES.contains(&f.package.as_str()))
        .collect();
    assert!(
        !functions.is_empty(),
        "no function is in packages {PACKAGES:?}"
    );
    functions.sort_by(|a, b| a.name.cmp(&b.name));

    let mut out = String::from("# Functions\n\n");
    let mut reached = BTreeSet::new();
    for function in &functions {
        let params: Vec<String> = function
            .params
            .iter()
            .map(|param| format!("{}: {}", param.name, param.ty))
            .collect();
        writeln!(
            out,
            "fn {}({}) -> {}  [{:?}]",
            function.name,
            params.join(", "),
            function.returns,
            function.ffi_mode
        )
        .unwrap();
        for ty in function
            .params
            .iter()
            .map(|p| &p.ty)
            .chain([&function.returns])
        {
            reach(ty, &model.types, &mut reached);
        }
    }

    out.push_str("\n# Types\n");
    for name in &reached {
        let ty = model.types.iter().find(|t| &t.name == name).unwrap();
        out.push('\n');
        match ty.kind {
            TypeKind::Struct => struct_layout(ty, &model.types, &mut out),
            // Only the representation: the enums the particle ABI names
            // (StatusCode) are shared, and gain variants for other packages.
            TypeKind::Enum => writeln!(out, "enum {} : {}", ty.name, ty.repr).unwrap(),
            TypeKind::Primitive | TypeKind::Callback => {
                unreachable!("primitives and callbacks are not listed")
            }
        }
    }
    out
}

/// Record the struct and enum types `ty` names, and the ones their fields
/// name in turn.
fn reach(ty: &str, types: &[TypeDef], reached: &mut BTreeSet<String>) {
    let ty = ty.trim_start_matches("*const ").trim_start_matches("*mut ");
    let ty = parse_fixed_array(ty).map_or(ty, |(inner, _)| inner);
    if parse_asset_ref(ty).is_some() {
        return;
    }
    let Some(def) = types.iter().find(|t| t.name == ty) else {
        return;
    };
    if def.kind == TypeKind::Primitive || !reached.insert(def.name.clone()) {
        return;
    }
    for field in &def.fields {
        reach(&field.ty, types, reached);
    }
}

/// A struct's fields with their repr(C) offsets, and its size and alignment.
fn struct_layout(ty: &TypeDef, types: &[TypeDef], out: &mut String) {
    let align = ty
        .fields
        .iter()
        .map(|f| field_alignment(&f.ty, types))
        .max()
        .unwrap_or(1);
    let FieldSize::Fixed(size) = compute_struct_size(&ty.fields, types) else {
        panic!("{} has a platform-dependent size", ty.name);
    };
    writeln!(out, "struct {} (size {size}, align {align}) {{", ty.name).unwrap();
    let mut offset: usize = 0;
    for field in &ty.fields {
        let field_align = field_alignment(&field.ty, types);
        offset = offset.div_ceil(field_align) * field_align;
        writeln!(out, "    @{offset:>3} {}: {}", field.name, field.ty).unwrap();
        let FieldSize::Fixed(field_bytes) = field_size(&field.ty, types) else {
            unreachable!("the struct size is fixed");
        };
        offset += field_bytes;
    }
    out.push_str("}\n");
}
