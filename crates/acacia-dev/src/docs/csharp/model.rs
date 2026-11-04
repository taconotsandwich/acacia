//! What `docfx metadata` writes: a YAML file per type, whose first item is the
//! type and the rest its members. Only what the pages use is read, and a member
//! kind this does not know fails the parse, so a DocFX upgrade that changes the
//! shape says so.

use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct TypeFile {
    pub(super) items: Vec<Item>,
    #[serde(default)]
    pub(super) references: Vec<Reference>,
}

/// The name DocFX shows for an id it mentions, such as a framework type's. It has
/// none for a `cref` to a member that does not exist.
#[derive(Deserialize)]
pub(super) struct Reference {
    pub(super) uid: String,
    pub(super) name: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub(super) enum ItemKind {
    Namespace,
    Class,
    Struct,
    Interface,
    Enum,
    Delegate,
    Constructor,
    Field,
    Property,
    Event,
    Method,
    Operator,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Item {
    pub(super) uid: String,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) full_name: String,
    #[serde(rename = "type")]
    pub(super) kind: ItemKind,
    pub(super) namespace: Option<String>,
    pub(super) summary: Option<String>,
    pub(super) remarks: Option<String>,
    #[serde(default)]
    pub(super) example: Vec<String>,
    pub(super) syntax: Option<Syntax>,
    #[serde(default)]
    pub(super) exceptions: Vec<Exception>,
    #[serde(default)]
    pub(super) inheritance: Vec<String>,
    #[serde(default)]
    pub(super) implements: Vec<String>,
    #[serde(default)]
    pub(super) derived_classes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Syntax {
    pub(super) content: String,
    #[serde(default)]
    pub(super) parameters: Vec<Parameter>,
    #[serde(default)]
    pub(super) type_parameters: Vec<Parameter>,
    #[serde(rename = "return")]
    pub(super) returns: Option<Returns>,
}

#[derive(Deserialize)]
pub(super) struct Parameter {
    pub(super) id: String,
    pub(super) description: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Returns {
    pub(super) description: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Exception {
    #[serde(rename = "type")]
    pub(super) uid: String,
    pub(super) description: Option<String>,
}
