use std::collections::{BTreeMap, BTreeSet};

use super::super::type_alias;
use super::{
    RustApiEntry, entry, extension_trait_impl, find_single_colon, find_top_level_paren, free_item_module_home,
    is_excluded_type, is_script_decl_path, is_script_module_path, is_trait_impl_header, last_ident, last_type_ident,
    returns_option_or_result, split_fn_signature, split_owner_and_member, strip_fn_prefix, strip_generics,
    takes_script_context, takes_self,
};

/// State accumulated over one pass of `cargo public-api` output.
pub(super) struct PublicApiParser<'a> {
    crate_name: &'a str,
    target_assembly: &'a str,
    pub_structs: &'a BTreeMap<String, Vec<String>>,
    raw_entries: Vec<RustApiEntry>,
    enum_types: BTreeSet<String>,
    data_enums: BTreeSet<String>,
    enum_variants: BTreeMap<String, BTreeSet<String>>,
    data_variants: BTreeSet<(String, String)>,
    free_fn_mods: BTreeMap<String, (BTreeSet<String>, bool)>,
    free_const_mods: BTreeMap<String, BTreeSet<String>>,
    script_types: BTreeSet<String>,
    script_free_fns: BTreeSet<String>,
    script_free_consts: BTreeSet<String>,
    script_statics: BTreeSet<String>,
    script_macros: BTreeSet<String>,
    /// The types each extension trait is implemented for.
    extended_types: BTreeMap<String, BTreeSet<String>>,
    in_trait_impl: bool,
    in_trait_def: bool,
    current_enum: Option<String>,
}

impl<'a> PublicApiParser<'a> {
    pub(super) fn new(
        crate_name: &'a str,
        target_assembly: &'a str,
        pub_structs: &'a BTreeMap<String, Vec<String>>,
    ) -> Self {
        Self {
            crate_name,
            target_assembly,
            pub_structs,
            raw_entries: Vec::new(),
            enum_types: BTreeSet::new(),
            data_enums: BTreeSet::new(),
            enum_variants: BTreeMap::new(),
            data_variants: BTreeSet::new(),
            free_fn_mods: BTreeMap::new(),
            free_const_mods: BTreeMap::new(),
            script_types: BTreeSet::new(),
            script_free_fns: BTreeSet::new(),
            script_free_consts: BTreeSet::new(),
            script_statics: BTreeSet::new(),
            script_macros: BTreeSet::new(),
            extended_types: BTreeMap::new(),
            in_trait_impl: false,
            in_trait_def: false,
            current_enum: None,
        }
    }

    pub(super) fn parse_line(&mut self, line: &str) {
        if line.starts_with("impl") || line.starts_with("unsafe impl") {
            self.current_enum = None;
            self.in_trait_def = false;
            self.in_trait_impl = is_trait_impl_header(line);
            if let Some((trait_name, extended)) = extension_trait_impl(line) {
                self.extended_types.entry(trait_name).or_default().insert(extended);
            }
        } else if line.starts_with("pub mod ") {
            self.reset_items();
        } else if let Some(rest) = line.strip_prefix("pub struct ") {
            self.reset_items();
            self.push_struct(rest);
        } else if let Some(rest) = line.strip_prefix("pub enum ") {
            self.in_trait_impl = false;
            self.in_trait_def = false;
            self.begin_enum(rest);
        } else if let Some(rest) = line
            .strip_prefix("pub trait ")
            .or_else(|| line.strip_prefix("pub unsafe trait "))
        {
            self.in_trait_impl = false;
            self.in_trait_def = true;
            self.current_enum = None;
            self.push_plain_item("trait", rest);
        } else if let Some(rest) = line.strip_prefix("pub union ") {
            self.reset_items();
            self.push_plain_item("union", rest);
        } else if let Some(rest) = line.strip_prefix("pub type ") {
            self.parse_type_alias(rest);
        } else if let Some(rest) = strip_fn_prefix(line) {
            self.parse_fn(rest);
        } else if let Some(rest) = line.strip_prefix("pub const ") {
            self.parse_const(rest);
        } else if let Some(rest) = line.strip_prefix("pub static ") {
            self.parse_static(rest);
        } else if let Some(rest) = line.strip_prefix("pub macro ") {
            self.parse_macro(rest);
        } else if let Some(rest) = line.strip_prefix("pub ") {
            self.parse_member(rest);
        }
    }

    pub(super) fn finish(mut self) -> Vec<RustApiEntry> {
        self.emit_free_items();
        self.emit_enums();
        self.tag_extension_traits();
        self.tag_script_api();
        let mut deduped: BTreeSet<RustApiEntry> = self.raw_entries.into_iter().collect();
        // Drop `enum` if same type was also seen as `data_enum` via another path.
        for data_enum in &self.data_enums {
            let mut key = entry(self.crate_name, self.target_assembly, "enum", data_enum, "", "");
            key.is_script_api = self.script_types.contains(data_enum);
            deduped.remove(&key);
        }
        deduped.into_iter().collect()
    }

    fn push_entry(&mut self, kind: &str, type_name: &str, member_name: &str, detail: &str) {
        self.raw_entries.push(entry(
            self.crate_name,
            self.target_assembly,
            kind,
            type_name,
            member_name,
            detail,
        ));
    }

    /// Clears the item context: the enclosing trait impl, trait definition and enum.
    fn reset_items(&mut self) {
        self.in_trait_impl = false;
        self.in_trait_def = false;
        self.current_enum = None;
    }

    fn push_struct(&mut self, rest: &str) {
        if let Some(type_name) = last_type_ident(rest)
            && !is_excluded_type(&type_name)
        {
            if is_script_decl_path(rest) {
                self.script_types.insert(type_name.clone());
            }
            let detail = self
                .pub_structs
                .get(&type_name)
                .filter(|fields| !fields.is_empty())
                .map(|fields| format!("pub_fields={}", fields.join(",")))
                .unwrap_or_default();
            self.push_entry("struct", &type_name, "", &detail);
        }
    }

    fn push_plain_item(&mut self, kind: &str, rest: &str) {
        if let Some(type_name) = last_type_ident(rest)
            && !is_excluded_type(&type_name)
        {
            if is_script_decl_path(rest) {
                self.script_types.insert(type_name.clone());
            }
            self.push_entry(kind, &type_name, "", "");
        }
    }

    fn begin_enum(&mut self, rest: &str) {
        if let Some(type_name) = last_type_ident(rest) {
            if !is_excluded_type(&type_name) {
                if is_script_decl_path(rest) {
                    self.script_types.insert(type_name.clone());
                }
                self.enum_types.insert(type_name.clone());
                self.current_enum = Some(type_name);
            } else {
                self.current_enum = None;
            }
        }
    }

    fn parse_type_alias(&mut self, rest: &str) {
        let (path_part, rhs_opt) = match rest.split_once('=') {
            Some((lhs, rhs)) => (lhs.trim(), Some(rhs.trim())),
            None => (rest.trim(), None),
        };
        // Associated types (`Trait::Item` / `Type::Item`) have an uppercase owner
        // segment; module-level `pub type` aliases do not and can appear directly
        // after an `impl` or `trait` block in `cargo-public-api` output.
        if split_owner_and_member(path_part).is_some() {
            return;
        }
        self.reset_items();
        if let Some(type_name) = last_type_ident(path_part)
            && !is_excluded_type(&type_name)
        {
            if is_script_module_path(path_part) {
                self.script_types.insert(type_name.clone());
            }
            let detail = rhs_opt
                .and_then(type_alias::parse_alias_target)
                .map(|(pkg, ty)| format!("alias_of={pkg}::{ty}"))
                .unwrap_or_default();
            self.push_entry("type_alias", &type_name, "", &detail);
        }
    }

    fn parse_fn(&mut self, rest: &str) {
        let (path_part, params_part) = split_fn_signature(rest);
        let is_self = takes_self(params_part);
        let fallible = returns_option_or_result(rest);
        if let Some((owner, member)) = split_owner_and_member(path_part) {
            if self.in_trait_impl {
                return;
            }
            if !is_excluded_type(&owner) {
                let base = if self.in_trait_def {
                    "trait"
                } else if is_self {
                    "self"
                } else if takes_script_context(params_part) {
                    "ctx"
                } else {
                    "assoc"
                };
                let detail = if fallible {
                    format!("{base}|fallible")
                } else {
                    base.to_owned()
                };
                self.push_entry("method", &owner, &member, &detail);
            }
        } else if let Some(fn_name) = last_ident(path_part) {
            self.reset_items();
            if is_script_module_path(path_part) {
                self.script_free_fns.insert(fn_name.clone());
            }
            let slot = self.free_fn_mods.entry(fn_name).or_default();
            if let Some(home) = free_item_module_home(path_part) {
                slot.0.insert(home);
            }
            if fallible {
                slot.1 = true;
            }
        }
    }

    fn parse_const(&mut self, rest: &str) {
        let end = find_single_colon(rest).unwrap_or(rest.len());
        let path_part = rest[..end].trim();
        if let Some((owner, member)) = split_owner_and_member(path_part) {
            if self.in_trait_impl {
                return;
            }
            if !is_excluded_type(&owner) {
                self.push_entry("const", &owner, &member, "");
            }
        } else if let Some(const_name) = last_ident(path_part) {
            self.reset_items();
            if is_script_module_path(path_part) {
                self.script_free_consts.insert(const_name.clone());
            }
            let slot = self.free_const_mods.entry(const_name).or_default();
            if let Some(home) = free_item_module_home(path_part) {
                slot.insert(home);
            }
        }
    }

    fn parse_static(&mut self, rest: &str) {
        self.reset_items();
        let rest = rest.strip_prefix("mut ").unwrap_or(rest);
        let end = find_single_colon(rest).unwrap_or(rest.len());
        let path_part = rest[..end].trim();
        if let Some(static_name) = last_ident(path_part) {
            if is_script_module_path(path_part) {
                self.script_statics.insert(static_name.clone());
            }
            self.push_entry("static", "", &static_name, "");
        }
    }

    fn parse_macro(&mut self, rest: &str) {
        self.reset_items();
        let path_part = rest.split('!').next().unwrap_or(rest).trim();
        if let Some(macro_name) = last_ident(path_part) {
            if is_script_module_path(path_part) {
                self.script_macros.insert(macro_name.clone());
            }
            self.push_entry("macro", "", &macro_name, "");
        }
    }

    /// Handles the remaining `pub path::Item...` lines: struct fields, enum variant
    /// fields and enum variants.
    fn parse_member(&mut self, rest: &str) {
        if self.in_trait_impl {
            return;
        }
        match find_single_colon(rest) {
            Some(colon_idx) => self.parse_field(&rest[..colon_idx]),
            None => self.parse_variant(rest),
        }
    }

    /// A `: Type` member is a struct field (`Type::field: T`) or an enum variant
    /// field (`Enum::Variant::field: T`).
    fn parse_field(&mut self, path_part: &str) {
        let path_part = path_part.trim();
        let segs: Vec<&str> = path_part.split("::").collect();
        if let Some(enum_name) = self.current_enum.clone()
            && segs.len() >= 3
            && strip_generics(segs[segs.len() - 3]) == enum_name.as_str()
        {
            let variant = segs[segs.len() - 2];
            let field = segs[segs.len() - 1];
            self.data_enums.insert(enum_name.clone());
            self.data_variants.insert((enum_name.clone(), variant.to_owned()));
            self.enum_variants
                .entry(enum_name.clone())
                .or_default()
                .insert(variant.to_owned());
            self.push_entry("variant_field", &format!("{enum_name}::{variant}"), field, "");
            return;
        }
        if let Some((owner, field)) = split_owner_and_member(path_part)
            && !is_excluded_type(&owner)
        {
            self.push_entry("field", &owner, &field, "");
        }
    }

    /// A member without `: Type` is an enum variant (`Enum::Variant`,
    /// `Enum::Variant = 0`, or tuple variant `Enum::Variant(T1, T2)`).
    fn parse_variant(&mut self, rest: &str) {
        let without_disc = rest.split('=').next().unwrap_or(rest).trim();
        let (path_part, is_tuple_variant) = match find_top_level_paren(without_disc) {
            Some(idx) => (without_disc[..idx].trim(), true),
            None => (without_disc, false),
        };
        if let Some((owner, variant)) = split_owner_and_member(path_part)
            && !is_excluded_type(&owner)
        {
            self.enum_types.insert(owner.clone());
            if is_tuple_variant {
                self.data_enums.insert(owner.clone());
                self.data_variants.insert((owner.clone(), variant.clone()));
            }
            self.enum_variants.entry(owner).or_default().insert(variant);
        }
    }

    /// Emits module-level free functions and constants with their enclosing
    /// module / crate-domain homes.
    fn emit_free_items(&mut self) {
        for (fn_name, (mods, fallible)) in &self.free_fn_mods {
            let mut parts = Vec::new();
            if !mods.is_empty() {
                let joined = mods.iter().cloned().collect::<Vec<_>>().join(",");
                parts.push(format!("mods={joined}"));
            }
            if *fallible {
                parts.push("fallible".to_owned());
            }
            let detail = parts.join("|");
            self.raw_entries
                .push(entry(self.crate_name, self.target_assembly, "fn", "", fn_name, &detail));
        }
        for (const_name, mods) in &self.free_const_mods {
            let detail = if mods.is_empty() {
                String::new()
            } else {
                let joined = mods.iter().cloned().collect::<Vec<_>>().join(",");
                format!("mods={joined}")
            };
            self.raw_entries.push(entry(
                self.crate_name,
                self.target_assembly,
                "const",
                "",
                const_name,
                &detail,
            ));
        }
    }

    /// Emits enum declarations (`enum` vs `data_enum`) and their variants.
    fn emit_enums(&mut self) {
        for enum_name in &self.enum_types {
            let kind = if self.data_enums.contains(enum_name) {
                "data_enum"
            } else {
                "enum"
            };
            self.raw_entries
                .push(entry(self.crate_name, self.target_assembly, kind, enum_name, "", ""));
            if let Some(variants) = self.enum_variants.get(enum_name) {
                for variant in variants {
                    let detail = if self.data_variants.contains(&(enum_name.clone(), variant.clone())) {
                        "data"
                    } else {
                        "unit"
                    };
                    self.raw_entries.push(entry(
                        self.crate_name,
                        self.target_assembly,
                        "variant",
                        enum_name,
                        variant,
                        detail,
                    ));
                }
            }
        }
    }

    /// Records on each extension trait's row the types it extends, so its
    /// methods can pair with the C# members of those types.
    fn tag_extension_traits(&mut self) {
        for item in &mut self.raw_entries {
            if item.kind == "trait"
                && let Some(extended) = self.extended_types.get(&item.type_name)
            {
                let extended: Vec<&str> = extended.iter().map(String::as_str).collect();
                item.detail = format!("extends={}", extended.join(","));
            }
        }
    }

    /// Tags each entry with whether it belongs to the crate's `pub mod script`
    /// surface (directly exported, or a member of an exported type).
    fn tag_script_api(&mut self) {
        for item in &mut self.raw_entries {
            if !item.type_name.is_empty() {
                let owner = item.type_name.split("::").next().unwrap_or(&item.type_name);
                item.is_script_api = self.script_types.contains(owner);
            } else {
                item.is_script_api = match item.kind.as_str() {
                    "fn" => self.script_free_fns.contains(&item.member_name),
                    "const" => self.script_free_consts.contains(&item.member_name),
                    "static" => self.script_statics.contains(&item.member_name),
                    "macro" => self.script_macros.contains(&item.member_name),
                    "attribute" => true,
                    _ => false,
                };
            }
        }
    }
}
