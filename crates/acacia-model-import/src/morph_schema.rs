//! Morph binding schemas.
//!
//! A morph-bearing node's morph target names are a build-time contract. A C#
//! source generator turns each [`MorphBindingSchema`] into one typed class
//! whose members address the runtime weight array *positionally*, so this
//! module's job is to say -- deterministically, from the model document alone
//! -- which node owns which morph set and what its generated class is called.
//!
//! # Target order is the contract
//!
//! [`MorphBindingSchema::targets`] is filled from the exact vector the emitter
//! writes into `MorphTargetData`, so index `i` of the schema is index `i` of
//! the runtime morph set. A reordered schema would silently drive the wrong
//! target, which is why the emitter passes the written names through rather
//! than re-deriving them from the document.
//!
//! # Class names
//!
//! [`ModelMesh`](crate::ModelMesh) has no name, so the human-facing half of a
//! class name comes from the node that renders the mesh: the default is
//! `<ModelFileStem><NodeName>Morphs`, PascalCase-folded exactly the way the
//! generator's `GeneratorNaming.ManagedPropertyName` folds a descriptor key so
//! an author reading either side sees the same shape.
//! [`ModelImportSettings::morph_bindings`](crate::ModelImportSettings) replaces
//! it per node. Either way the result must be a valid, non-keyword C#
//! identifier, and two nodes of one model may not claim the same class name --
//! the generated classes would collide in one compilation unit.

use std::collections::BTreeMap;

use acacia_asset::AssetRegistryError;

use crate::document::{ModelDocument, NodeAttachment};

/// Suffix every derived class name carries.
const CLASS_NAME_SUFFIX: &str = "Morphs";

/// One morph-bearing mesh's binding schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MorphBindingSchema {
    /// Index into [`ModelDocument::meshes`], matching the emitter's
    /// `morph/{index}.acaciadata` fragment.
    pub mesh_index: usize,
    /// Name of the lowest-indexed node that renders this mesh, or
    /// `Mesh{mesh_index}` when no node does.
    pub node_name: String,
    /// The C# class the source generator emits. A valid C# identifier.
    pub class_name: String,
    /// Morph target names in `MorphTargetData` order.
    pub targets: Vec<String>,
}

/// Build one schema per entry of `morph_targets_by_mesh`.
///
/// `morph_targets_by_mesh` pairs a mesh index with the target names the emitter
/// wrote into that mesh's `MorphTargetData`, in that exact order.
/// `class_overrides` maps a node name to an explicit class name; an override is
/// held to the same identifier rules as a derived name.
pub fn build_morph_binding_schemas(
    doc: &ModelDocument,
    model_stem: &str,
    class_overrides: &BTreeMap<String, String>,
    morph_targets_by_mesh: &[(usize, Vec<String>)],
) -> Result<Vec<MorphBindingSchema>, AssetRegistryError> {
    let mut schemas = Vec::with_capacity(morph_targets_by_mesh.len());
    let mut claimed: BTreeMap<String, String> = BTreeMap::new();
    for (mesh_index, targets) in morph_targets_by_mesh {
        let node_name = morph_render_node_name(doc, *mesh_index);
        let class_name = resolve_class_name(model_stem, &node_name, class_overrides)?;
        if let Some(previous) = claimed.insert(class_name.clone(), node_name.clone()) {
            return Err(AssetRegistryError::Import(format!(
                "morph binding class name '{class_name}' is claimed by both node '{previous}' and \
                 node '{node_name}'; set a distinct morph_bindings.\"{node_name}\" class name"
            )));
        }
        schemas.push(MorphBindingSchema {
            mesh_index: *mesh_index,
            node_name,
            class_name,
            targets: targets.clone(),
        });
    }
    Ok(schemas)
}

/// The name of the lowest-indexed node rendering `mesh_index`, falling back to
/// `Mesh{mesh_index}` when the mesh is rendered by no node.
#[must_use]
pub fn morph_render_node_name(doc: &ModelDocument, mesh_index: usize) -> String {
    doc.nodes
        .iter()
        .find(|node| matches!(node.attachment, NodeAttachment::Mesh { mesh } if mesh == mesh_index))
        .map(|node| node.name.clone())
        .unwrap_or_else(|| format!("Mesh{mesh_index}"))
}

/// `<ModelFileStem><NodeName>Morphs`, each part PascalCase-folded.
///
/// The fold and the leading-digit repair mirror
/// `GeneratorNaming.ManagedPropertyName`. The constant suffix keeps the result
/// non-empty and non-keyword, so a derived name is always an identifier.
#[must_use]
pub fn derive_morph_class_name(model_stem: &str, node_name: &str) -> String {
    let mut derived = pascal_fold(model_stem);
    derived.push_str(&pascal_fold(node_name));
    derived.push_str(CLASS_NAME_SUFFIX);
    repair_identifier_start(&derived)
}

/// Whether `value` is a valid, non-keyword C# identifier.
#[must_use]
pub fn is_csharp_identifier(value: &str) -> bool {
    let mut characters = value.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    if !(first == '_' || first.is_alphabetic()) {
        return false;
    }
    characters.all(|character| character == '_' || character.is_alphanumeric())
        && !is_csharp_keyword(value)
}

/// The override for `node_name` if it has one, else the derived name. Both are
/// held to the identifier rules; only an override can actually fail them.
fn resolve_class_name(
    model_stem: &str,
    node_name: &str,
    class_overrides: &BTreeMap<String, String>,
) -> Result<String, AssetRegistryError> {
    let (class_name, origin) = match class_overrides.get(node_name) {
        Some(override_name) => (override_name.trim().to_owned(), "override"),
        None => (derive_morph_class_name(model_stem, node_name), "derived"),
    };
    if !is_csharp_identifier(&class_name) {
        return Err(AssetRegistryError::Import(format!(
            "morph binding {origin} class name '{class_name}' for node '{node_name}' is not a \
             valid C# identifier; set a valid morph_bindings.\"{node_name}\" class name"
        )));
    }
    Ok(class_name)
}

/// Drop every non-alphanumeric character, uppercasing the character that
/// follows it (and the first one).
fn pascal_fold(value: &str) -> String {
    let mut folded = String::with_capacity(value.len());
    let mut uppercase = true;
    for character in value.chars() {
        if !character.is_alphanumeric() {
            uppercase = true;
            continue;
        }
        if uppercase {
            folded.extend(character.to_uppercase());
        } else {
            folded.push(character);
        }
        uppercase = false;
    }
    folded
}

/// Prefix `_` when the folded name is empty or starts with a digit, exactly as
/// the generator repairs a property name.
fn repair_identifier_start(value: &str) -> String {
    match value.chars().next() {
        Some(first) if !first.is_numeric() => value.to_owned(),
        _ => format!("_{value}"),
    }
}

/// Reserved and contextual C# keywords, rejected as class names because
/// `SyntaxFacts` rejects them in the generator.
fn is_csharp_keyword(value: &str) -> bool {
    const RESERVED: &[&str] = &[
        "abstract",
        "as",
        "base",
        "bool",
        "break",
        "byte",
        "case",
        "catch",
        "char",
        "checked",
        "class",
        "const",
        "continue",
        "decimal",
        "default",
        "delegate",
        "do",
        "double",
        "else",
        "enum",
        "event",
        "explicit",
        "extern",
        "false",
        "finally",
        "fixed",
        "float",
        "for",
        "foreach",
        "goto",
        "if",
        "implicit",
        "in",
        "int",
        "interface",
        "internal",
        "is",
        "lock",
        "long",
        "namespace",
        "new",
        "null",
        "object",
        "operator",
        "out",
        "override",
        "params",
        "private",
        "protected",
        "public",
        "readonly",
        "ref",
        "return",
        "sbyte",
        "sealed",
        "short",
        "sizeof",
        "stackalloc",
        "static",
        "string",
        "struct",
        "switch",
        "this",
        "throw",
        "true",
        "try",
        "typeof",
        "uint",
        "ulong",
        "unchecked",
        "unsafe",
        "ushort",
        "using",
        "virtual",
        "void",
        "volatile",
        "while",
    ];
    const CONTEXTUAL: &[&str] = &[
        "add",
        "alias",
        "and",
        "ascending",
        "args",
        "async",
        "await",
        "by",
        "descending",
        "dynamic",
        "equals",
        "file",
        "from",
        "get",
        "global",
        "group",
        "init",
        "into",
        "join",
        "let",
        "managed",
        "nameof",
        "nint",
        "not",
        "notnull",
        "nuint",
        "on",
        "or",
        "orderby",
        "partial",
        "record",
        "remove",
        "required",
        "scoped",
        "select",
        "set",
        "unmanaged",
        "value",
        "var",
        "when",
        "where",
        "with",
        "yield",
    ];
    RESERVED.contains(&value) || CONTEXTUAL.contains(&value)
}

#[cfg(test)]
#[path = "tests/morph_schema/mod.rs"]
mod tests;
