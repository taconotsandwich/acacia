//! Generates and checks freshness of `.config/rust-public-api.tsv` using
//! `cargo-public-api` on the pinned Miri nightly from `.config/dev-tools.toml`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

use super::derive_attributes::{self, DeriveAttributeCatalog};
use super::script_crates::{features_for_crate, target_assembly_for_crate};
use super::script_module;
use super::type_alias;

/// Checked-in Rust public API list consumed by `Acacia.Analyzers`.
pub const RUST_PUBLIC_API_PATH: &str = ".config/rust-public-api.tsv";

/// A normalized public Rust API entry written to `.config/rust-public-api.tsv`.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RustApiEntry {
    pub crate_name: String,
    pub target_assembly: String,
    pub kind: String,
    pub type_name: String,
    pub member_name: String,
    pub detail: String,
    pub is_script_api: bool,
}

impl RustApiEntry {
    pub fn to_tsv_line(&self) -> String {
        let script_col = if self.is_script_api { "script" } else { "" };
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.crate_name, self.target_assembly, self.kind, self.type_name, self.member_name, self.detail, script_col
        )
    }
}

/// Pins read from `.config/dev-tools.toml`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicApiPins {
    pub cargo_public_api: String,
    pub miri_toolchain: String,
}

/// Read `cargo-public-api` and `miri-toolchain` from `.config/dev-tools.toml`.
pub fn read_pins(root: &Path) -> Result<PublicApiPins, String> {
    let path = root.join(".config/dev-tools.toml");
    let text = fs::read_to_string(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
    let table: toml::Value = toml::from_str(&text).map_err(|error| format!("parse {}: {error}", path.display()))?;
    let get = |key: &str| {
        table
            .get(key)
            .and_then(toml::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!(".config/dev-tools.toml is missing `{key}`"))
    };
    Ok(PublicApiPins {
        cargo_public_api: get("cargo-public-api")?,
        miri_toolchain: get("miri-toolchain")?,
    })
}

/// Verify that `cargo-public-api` is installed at the pinned version.
pub fn verify_tool_pin(pins: &PublicApiPins) -> Result<(), String> {
    let output = Command::new("cargo-public-api")
        .arg("--version")
        .output()
        .map_err(|error| format!("failed to run `cargo-public-api --version`: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "`cargo-public-api --version` exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = format!("cargo-public-api {}", pins.cargo_public_api);
    if !stdout.trim().starts_with(&expected) {
        return Err(format!(
            "cargo-public-api pin mismatch: expected `{expected}`, found `{}`",
            stdout.trim()
        ));
    }
    Ok(())
}

/// Run `cargo-public-api` over every workspace crate that declares
/// `pub mod script` and render the `.config/rust-public-api.tsv` document.
///
/// Crates without a `pub mod script` contribute nothing.
pub fn generate_tsv(root: &Path) -> Result<String, String> {
    let pins = read_pins(root)?;
    verify_tool_pin(&pins)?;

    let script_crates = script_module::discover_script_crates(root)?;
    let attr_catalog = derive_attributes::collect_attribute_catalog(root)?;
    let target_dir = root.join("target/acacia-dev/public-api");
    let mut entries = BTreeSet::new();
    let mut crate_cache: BTreeMap<String, Vec<RustApiEntry>> = BTreeMap::new();
    let total = script_crates.len();

    for (idx, info) in script_crates.iter().enumerate() {
        eprintln!("rust-public-api: [{}/{}] {}", idx + 1, total, info.package);
        let target_assembly = target_assembly_for_crate(&info.package);
        let features = features_for_crate(&info.package);
        let raw = run_cargo_public_api(root, &target_dir, &pins.miri_toolchain, &info.package, features)?;
        let pub_structs = derive_attributes::collect_pub_struct_field_order(root, &info.package)?;
        let all_crate_entries =
            parse_public_api_output_with_structs(&info.package, target_assembly, &raw, &pub_structs);
        crate_cache.insert(info.package.clone(), all_crate_entries);
        for entry in parse_script_api_output_with_structs(
            &info.package,
            target_assembly,
            &raw,
            &pub_structs,
            &info.exported_names,
            &attr_catalog,
        ) {
            entries.insert(entry);
        }
    }

    expand_workspace_type_aliases(root, &target_dir, &pins.miri_toolchain, &mut crate_cache, &mut entries)?;

    Ok(render_tsv(&pins, &entries))
}

/// Run `cargo-public-api` over `packages` treating all public items as script
/// candidates (used by the `script-seed` report mode).
pub fn generate_all_public_seed_tsv(root: &Path, packages: &[&str]) -> Result<String, String> {
    let pins = read_pins(root)?;
    verify_tool_pin(&pins)?;

    let target_dir = root.join("target/acacia-dev/public-api");
    let mut entries = BTreeSet::new();
    let mut crate_cache: BTreeMap<String, Vec<RustApiEntry>> = BTreeMap::new();
    let total = packages.len();

    for (idx, &package) in packages.iter().enumerate() {
        eprintln!("rust-public-api (seed): [{}/{}] {}", idx + 1, total, package);
        let target_assembly = target_assembly_for_crate(package);
        let features = features_for_crate(package);
        let raw = run_cargo_public_api(root, &target_dir, &pins.miri_toolchain, package, features)?;
        let pub_structs = derive_attributes::collect_pub_struct_field_order(root, package)?;
        let all_crate_entries = parse_public_api_output_with_structs(package, target_assembly, &raw, &pub_structs);
        crate_cache.insert(package.to_owned(), all_crate_entries.clone());
        for mut item in all_crate_entries {
            item.is_script_api = true;
            entries.insert(item);
        }
    }

    expand_workspace_type_aliases(root, &target_dir, &pins.miri_toolchain, &mut crate_cache, &mut entries)?;

    for attr_entry in derive_attributes::collect_workspace_attributes(root)? {
        entries.insert(attr_entry);
    }

    Ok(render_tsv(&pins, &entries))
}

fn expand_workspace_type_aliases(
    root: &Path,
    target_dir: &Path,
    toolchain: &str,
    crate_cache: &mut BTreeMap<String, Vec<RustApiEntry>>,
    entries: &mut BTreeSet<RustApiEntry>,
) -> Result<(), String> {
    type_alias::expand_type_aliases_with_provider(entries, |pkg| {
        if let Some(cached) = crate_cache.get(pkg) {
            return Ok(Some(cached.clone()));
        }
        if !root.join("crates").join(pkg).join("src/lib.rs").is_file() {
            return Ok(None);
        }
        eprintln!("rust-public-api: [alias-target] {pkg}");
        let target_assembly = target_assembly_for_crate(pkg);
        let features = features_for_crate(pkg);
        let raw = run_cargo_public_api(root, target_dir, toolchain, pkg, features)?;
        let pub_structs = derive_attributes::collect_pub_struct_field_order(root, pkg)?;
        let parsed = parse_public_api_output_with_structs(pkg, target_assembly, &raw, &pub_structs);
        crate_cache.insert(pkg.to_owned(), parsed.clone());
        Ok(Some(parsed))
    })
}

/// Render normalized entries to deterministic TSV text.
pub fn render_tsv(pins: &PublicApiPins, entries: &BTreeSet<RustApiEntry>) -> String {
    let mut out = String::new();
    out.push_str("# Generated by `cargo run -p acacia-dev-policy --bin naming-policy -- rust-public-api --write`\n");
    out.push_str(&format!(
        "# Tool: cargo-public-api {} on {}\n",
        pins.cargo_public_api, pins.miri_toolchain
    ));
    out.push_str("# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail\tscript\n");
    for entry in entries {
        out.push_str(&entry.to_tsv_line());
        out.push('\n');
    }
    out
}

/// Regenerate and write `.config/rust-public-api.tsv`.
pub fn write_checked_in_list(root: &Path) -> Result<usize, String> {
    let generated = generate_tsv(root)?;
    let path = root.join(RUST_PUBLIC_API_PATH);
    fs::write(&path, &generated).map_err(|error| format!("write {}: {error}", path.display()))?;
    let count = generated
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .count();
    Ok(count)
}

/// Check that `.config/rust-public-api.tsv` matches fresh `cargo-public-api`
/// output byte for byte.
pub fn check_freshness(root: &Path) -> Result<(), String> {
    let path = root.join(RUST_PUBLIC_API_PATH);
    let existing = fs::read_to_string(&path)
        .map_err(|error| format!("read {}: {error} (run rust-public-api --write)", path.display()))?;
    let generated = generate_tsv(root)?;
    if existing == generated {
        return Ok(());
    }
    let old_lines: BTreeSet<&str> = existing.lines().collect();
    let new_lines: BTreeSet<&str> = generated.lines().collect();
    let added: Vec<&str> = new_lines.difference(&old_lines).copied().take(20).collect();
    let removed: Vec<&str> = old_lines.difference(&new_lines).copied().take(20).collect();
    Err(format!(
        "{RUST_PUBLIC_API_PATH} is stale (+{} / -{} lines).\n\
         Run: cargo run -p acacia-dev-policy --bin naming-policy -- rust-public-api --write\n\
         Sample added:\n{}\nSample removed:\n{}",
        new_lines.difference(&old_lines).count(),
        old_lines.difference(&new_lines).count(),
        added.join("\n"),
        removed.join("\n"),
    ))
}

fn run_cargo_public_api(
    root: &Path,
    target_dir: &Path,
    toolchain: &str,
    package: &str,
    features: &str,
) -> Result<String, String> {
    let mut cmd = Command::new("cargo-public-api");
    cmd.current_dir(root)
        .env("RUSTUP_TOOLCHAIN", toolchain)
        .env("CARGO_TARGET_DIR", target_dir)
        .args(["-sss", "--color=never", "-p", package]);
    if !features.is_empty() {
        cmd.args(["--features", features]);
    }
    let output = cmd
        .output()
        .map_err(|error| format!("run cargo-public-api for {package}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo-public-api -p {package} failed ({}):\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| format!("non-UTF-8 output for {package}: {error}"))
}

/// Parse `cargo-public-api -sss --color=never` output for a single crate and
/// return only items on the crate's script API (exported via `pub mod script`,
/// directly or as a member of an exported type, plus any proc-macro or derive
/// helper attributes exported through `pub mod script`).
pub fn parse_script_api_output_with_structs(
    crate_name: &str,
    target_assembly: &str,
    text: &str,
    pub_structs: &BTreeMap<String, Vec<String>>,
    script_exports: &BTreeSet<String>,
    attr_catalog: &DeriveAttributeCatalog,
) -> Vec<RustApiEntry> {
    let mut entries: BTreeSet<RustApiEntry> =
        parse_public_api_output_with_structs(crate_name, target_assembly, text, pub_structs)
            .into_iter()
            .filter(|item| item.is_script_api)
            .collect();

    let mut exported_names = script_exports.clone();
    for raw_line in text.lines() {
        let line = strip_leading_attrs(raw_line.trim());
        if let Some(rest) = line.strip_prefix("pub use ") {
            let path = rest.split(';').next().unwrap_or(rest).trim();
            if is_script_module_path(path)
                && let Some(ident) = last_ident(path)
            {
                exported_names.insert(ident);
            }
        }
    }

    for name in &exported_names {
        if let Some(attr_target) = attr_catalog.proc_macro_attrs.get(name) {
            entries.insert(RustApiEntry {
                crate_name: crate_name.to_owned(),
                target_assembly: attr_target.clone(),
                kind: "attribute".to_owned(),
                type_name: String::new(),
                member_name: name.clone(),
                detail: "proc_macro_attribute".to_owned(),
                is_script_api: true,
            });
        }
        if let Some(helpers) = attr_catalog.derive_helpers_by_macro.get(name) {
            for (helper, helper_target) in helpers {
                entries.insert(RustApiEntry {
                    crate_name: crate_name.to_owned(),
                    target_assembly: helper_target.clone(),
                    kind: "attribute".to_owned(),
                    type_name: String::new(),
                    member_name: helper.clone(),
                    detail: "derive_helper".to_owned(),
                    is_script_api: true,
                });
            }
        }
    }

    entries.into_iter().collect()
}

/// Parse `cargo-public-api -sss --color=never` output for a single crate into
/// normalized `RustApiEntry` items without source-level struct field order.
pub fn parse_public_api_output(crate_name: &str, target_assembly: &str, text: &str) -> Vec<RustApiEntry> {
    parse_public_api_output_with_structs(crate_name, target_assembly, text, &BTreeMap::new())
}

/// Parse `cargo-public-api -sss --color=never` output for a single crate into
/// normalized `RustApiEntry` items, enriching structs with source-ordered
/// `pub_fields=...` metadata when all fields are `pub`.
///
/// - Skips Rust trait impls (`impl ... for ...`) and their associated items.
/// - Skips `#[doc(hidden)]` / `__private` items and `Ffi*` interop types.
/// - Promotes enums with any data-carrying variant field or tuple variant to
///   `data_enum`.
/// - Tags fallible methods/fns (`Option`/`Result` return) with `fallible`,
///   trait methods with `trait`, and free fns/consts with `mods=<home>`.
pub fn parse_public_api_output_with_structs(
    crate_name: &str,
    target_assembly: &str,
    text: &str,
    pub_structs: &BTreeMap<String, Vec<String>>,
) -> Vec<RustApiEntry> {
    let mut raw_entries: Vec<RustApiEntry> = Vec::new();
    let mut enum_types: BTreeSet<String> = BTreeSet::new();
    let mut data_enums: BTreeSet<String> = BTreeSet::new();
    let mut enum_variants: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut data_variants: BTreeSet<(String, String)> = BTreeSet::new();
    let mut free_fn_mods: BTreeMap<String, (BTreeSet<String>, bool)> = BTreeMap::new();
    let mut free_const_mods: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut script_types: BTreeSet<String> = BTreeSet::new();
    let mut script_free_fns: BTreeSet<String> = BTreeSet::new();
    let mut script_free_consts: BTreeSet<String> = BTreeSet::new();
    let mut script_statics: BTreeSet<String> = BTreeSet::new();
    let mut script_macros: BTreeSet<String> = BTreeSet::new();
    let mut in_trait_impl = false;
    let mut in_trait_def = false;
    let mut current_enum: Option<String> = None;

    for raw_line in text.lines() {
        let line = strip_leading_attrs(raw_line.trim());
        if line.is_empty() || line.contains("::__private") {
            continue;
        }

        if line.starts_with("impl") || line.starts_with("unsafe impl") {
            current_enum = None;
            in_trait_def = false;
            in_trait_impl = is_trait_impl_header(line);
            continue;
        }

        if line.starts_with("pub mod ") {
            in_trait_impl = false;
            in_trait_def = false;
            current_enum = None;
            continue;
        }

        if let Some(rest) = line.strip_prefix("pub struct ") {
            in_trait_impl = false;
            in_trait_def = false;
            current_enum = None;
            if let Some(type_name) = last_type_ident(rest)
                && !is_excluded_type(&type_name)
            {
                if is_script_decl_path(rest) {
                    script_types.insert(type_name.clone());
                }
                let detail = pub_structs
                    .get(&type_name)
                    .filter(|fields| !fields.is_empty())
                    .map(|fields| format!("pub_fields={}", fields.join(",")))
                    .unwrap_or_default();
                raw_entries.push(entry(crate_name, target_assembly, "struct", &type_name, "", &detail));
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("pub enum ") {
            in_trait_impl = false;
            in_trait_def = false;
            if let Some(type_name) = last_type_ident(rest) {
                if !is_excluded_type(&type_name) {
                    if is_script_decl_path(rest) {
                        script_types.insert(type_name.clone());
                    }
                    enum_types.insert(type_name.clone());
                    current_enum = Some(type_name);
                } else {
                    current_enum = None;
                }
            }
            continue;
        }

        if let Some(rest) = line
            .strip_prefix("pub trait ")
            .or_else(|| line.strip_prefix("pub unsafe trait "))
        {
            in_trait_impl = false;
            in_trait_def = true;
            current_enum = None;
            if let Some(type_name) = last_type_ident(rest)
                && !is_excluded_type(&type_name)
            {
                if is_script_decl_path(rest) {
                    script_types.insert(type_name.clone());
                }
                raw_entries.push(entry(crate_name, target_assembly, "trait", &type_name, "", ""));
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("pub union ") {
            in_trait_impl = false;
            in_trait_def = false;
            current_enum = None;
            if let Some(type_name) = last_type_ident(rest)
                && !is_excluded_type(&type_name)
            {
                if is_script_decl_path(rest) {
                    script_types.insert(type_name.clone());
                }
                raw_entries.push(entry(crate_name, target_assembly, "union", &type_name, "", ""));
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("pub type ") {
            let (path_part, rhs_opt) = match rest.split_once('=') {
                Some((lhs, rhs)) => (lhs.trim(), Some(rhs.trim())),
                None => (rest.trim(), None),
            };
            // Associated types (`Trait::Item` / `Type::Item`) have an uppercase owner
            // segment; module-level `pub type` aliases do not and can appear directly
            // after an `impl` or `trait` block in `cargo-public-api` output.
            if split_owner_and_member(path_part).is_some() {
                continue;
            }
            in_trait_impl = false;
            in_trait_def = false;
            current_enum = None;
            if let Some(type_name) = last_type_ident(path_part)
                && !is_excluded_type(&type_name)
            {
                if is_script_module_path(path_part) {
                    script_types.insert(type_name.clone());
                }
                let detail = rhs_opt
                    .and_then(type_alias::parse_alias_target)
                    .map(|(pkg, ty)| format!("alias_of={pkg}::{ty}"))
                    .unwrap_or_default();
                raw_entries.push(entry(
                    crate_name,
                    target_assembly,
                    "type_alias",
                    &type_name,
                    "",
                    &detail,
                ));
            }
            continue;
        }

        if let Some(rest) = strip_fn_prefix(line) {
            let (path_part, params_part) = split_fn_signature(rest);
            let is_self = params_part.trim_start().starts_with("&self")
                || params_part.trim_start().starts_with("&mut self")
                || params_part.trim_start().starts_with("self")
                || params_part.trim_start().starts_with("mut self");
            let fallible = returns_option_or_result(rest);
            if let Some((owner, member)) = split_owner_and_member(path_part) {
                if in_trait_impl {
                    continue;
                }
                if !is_excluded_type(&owner) {
                    let base = if in_trait_def {
                        "trait"
                    } else if is_self {
                        "self"
                    } else {
                        "assoc"
                    };
                    let detail = if fallible {
                        format!("{base}|fallible")
                    } else {
                        base.to_owned()
                    };
                    raw_entries.push(entry(crate_name, target_assembly, "method", &owner, &member, &detail));
                }
            } else if let Some(fn_name) = last_ident(path_part) {
                in_trait_impl = false;
                in_trait_def = false;
                current_enum = None;
                if is_script_module_path(path_part) {
                    script_free_fns.insert(fn_name.clone());
                }
                let slot = free_fn_mods.entry(fn_name).or_default();
                if let Some(home) = free_item_module_home(path_part) {
                    slot.0.insert(home);
                }
                if fallible {
                    slot.1 = true;
                }
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("pub const ") {
            let end = find_single_colon(rest).unwrap_or(rest.len());
            let path_part = rest[..end].trim();
            if let Some((owner, member)) = split_owner_and_member(path_part) {
                if in_trait_impl {
                    continue;
                }
                if !is_excluded_type(&owner) {
                    raw_entries.push(entry(crate_name, target_assembly, "const", &owner, &member, ""));
                }
            } else if let Some(const_name) = last_ident(path_part) {
                in_trait_impl = false;
                in_trait_def = false;
                current_enum = None;
                if is_script_module_path(path_part) {
                    script_free_consts.insert(const_name.clone());
                }
                let slot = free_const_mods.entry(const_name).or_default();
                if let Some(home) = free_item_module_home(path_part) {
                    slot.insert(home);
                }
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("pub static ") {
            in_trait_impl = false;
            in_trait_def = false;
            current_enum = None;
            let rest = rest.strip_prefix("mut ").unwrap_or(rest);
            let end = find_single_colon(rest).unwrap_or(rest.len());
            let path_part = rest[..end].trim();
            if let Some(static_name) = last_ident(path_part) {
                if is_script_module_path(path_part) {
                    script_statics.insert(static_name.clone());
                }
                raw_entries.push(entry(crate_name, target_assembly, "static", "", &static_name, ""));
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("pub macro ") {
            in_trait_impl = false;
            in_trait_def = false;
            current_enum = None;
            let path_part = rest.split('!').next().unwrap_or(rest).trim();
            if let Some(macro_name) = last_ident(path_part) {
                if is_script_module_path(path_part) {
                    script_macros.insert(macro_name.clone());
                }
                raw_entries.push(entry(crate_name, target_assembly, "macro", "", &macro_name, ""));
            }
            continue;
        }

        // Remaining `pub path::Item...` lines are struct fields or enum variants /
        // enum variant fields.
        if let Some(rest) = line.strip_prefix("pub ") {
            if in_trait_impl {
                continue;
            }
            if let Some(colon_idx) = find_single_colon(rest) {
                // Has `: Type` -> struct field (`Type::field: T`) or enum variant
                // field (`Enum::Variant::field: T`).
                let path_part = rest[..colon_idx].trim();
                let segs: Vec<&str> = path_part.split("::").collect();
                if let Some(ref enum_name) = current_enum
                    && segs.len() >= 3
                    && strip_generics(segs[segs.len() - 3]) == enum_name.as_str()
                {
                    let variant = segs[segs.len() - 2];
                    let field = segs[segs.len() - 1];
                    data_enums.insert(enum_name.clone());
                    data_variants.insert((enum_name.clone(), variant.to_owned()));
                    enum_variants
                        .entry(enum_name.clone())
                        .or_default()
                        .insert(variant.to_owned());
                    raw_entries.push(entry(
                        crate_name,
                        target_assembly,
                        "variant_field",
                        &format!("{enum_name}::{variant}"),
                        field,
                        "",
                    ));
                    continue;
                }
                if let Some((owner, field)) = split_owner_and_member(path_part)
                    && !is_excluded_type(&owner)
                {
                    raw_entries.push(entry(crate_name, target_assembly, "field", &owner, &field, ""));
                }
            } else {
                // No `: Type` -> enum variant (`Enum::Variant`, `Enum::Variant = 0`,
                // or tuple variant `Enum::Variant(T1, T2)`).
                let without_disc = rest.split('=').next().unwrap_or(rest).trim();
                let (path_part, is_tuple_variant) = match find_top_level_paren(without_disc) {
                    Some(idx) => (without_disc[..idx].trim(), true),
                    None => (without_disc, false),
                };
                if let Some((owner, variant)) = split_owner_and_member(path_part)
                    && !is_excluded_type(&owner)
                {
                    enum_types.insert(owner.clone());
                    if is_tuple_variant {
                        data_enums.insert(owner.clone());
                        data_variants.insert((owner.clone(), variant.clone()));
                    }
                    enum_variants.entry(owner).or_default().insert(variant);
                }
            }
        }
    }

    // Emit finalized module-level free functions and constants with their
    // enclosing module / crate-domain homes.
    for (fn_name, (mods, fallible)) in &free_fn_mods {
        let mut parts = Vec::new();
        if !mods.is_empty() {
            let joined = mods.iter().cloned().collect::<Vec<_>>().join(",");
            parts.push(format!("mods={joined}"));
        }
        if *fallible {
            parts.push("fallible".to_owned());
        }
        let detail = parts.join("|");
        raw_entries.push(entry(crate_name, target_assembly, "fn", "", fn_name, &detail));
    }
    for (const_name, mods) in &free_const_mods {
        let detail = if mods.is_empty() {
            String::new()
        } else {
            let joined = mods.iter().cloned().collect::<Vec<_>>().join(",");
            format!("mods={joined}")
        };
        raw_entries.push(entry(crate_name, target_assembly, "const", "", const_name, &detail));
    }

    // Emit finalized enum declarations (`enum` vs `data_enum`) and variants.
    for enum_name in &enum_types {
        let kind = if data_enums.contains(enum_name) {
            "data_enum"
        } else {
            "enum"
        };
        raw_entries.push(entry(crate_name, target_assembly, kind, enum_name, "", ""));
        if let Some(variants) = enum_variants.get(enum_name) {
            for variant in variants {
                let detail = if data_variants.contains(&(enum_name.clone(), variant.clone())) {
                    "data"
                } else {
                    "unit"
                };
                raw_entries.push(entry(
                    crate_name,
                    target_assembly,
                    "variant",
                    enum_name,
                    variant,
                    detail,
                ));
            }
        }
    }

    // Tag each entry with whether it belongs to the crate's `pub mod script`
    // surface (directly exported, or a member of an exported type).
    for item in &mut raw_entries {
        if !item.type_name.is_empty() {
            let owner = item.type_name.split("::").next().unwrap_or(&item.type_name);
            item.is_script_api = script_types.contains(owner);
        } else {
            item.is_script_api = match item.kind.as_str() {
                "fn" => script_free_fns.contains(&item.member_name),
                "const" => script_free_consts.contains(&item.member_name),
                "static" => script_statics.contains(&item.member_name),
                "macro" => script_macros.contains(&item.member_name),
                "attribute" => true,
                _ => false,
            };
        }
    }

    let mut deduped: BTreeSet<RustApiEntry> = raw_entries.into_iter().collect();
    // Drop `enum` if same type was also seen as `data_enum` via another path.
    for data_enum in &data_enums {
        let mut key = entry(crate_name, target_assembly, "enum", data_enum, "", "");
        key.is_script_api = script_types.contains(data_enum);
        deduped.remove(&key);
    }
    deduped.into_iter().collect()
}

fn entry(
    crate_name: &str,
    target_assembly: &str,
    kind: &str,
    type_name: &str,
    member_name: &str,
    detail: &str,
) -> RustApiEntry {
    RustApiEntry {
        crate_name: crate_name.to_owned(),
        target_assembly: target_assembly.to_owned(),
        kind: kind.to_owned(),
        type_name: type_name.to_owned(),
        member_name: member_name.to_owned(),
        detail: detail.to_owned(),
        is_script_api: false,
    }
}

/// Returns true when a `cargo-public-api` path is exported through `<crate>::script::...`.
fn is_script_module_path(path: &str) -> bool {
    let segs = split_path_segments(path);
    segs.len() >= 3 && strip_generics(segs[1]) == "script"
}

fn is_script_decl_path(rest: &str) -> bool {
    let end = find_single_colon(rest).unwrap_or(rest.len());
    let head = rest[..end]
        .split(['=', '{', ';', ' ', '('])
        .next()
        .unwrap_or(rest)
        .trim();
    is_script_module_path(head)
}

fn is_excluded_type(name: &str) -> bool {
    name.starts_with("Ffi") || name.ends_with("Ffi") || name == "NativeMethods"
}

fn strip_leading_attrs(mut line: &str) -> &str {
    loop {
        if let Some(rest) = line.strip_prefix("#[")
            && let Some(end) = rest.find("] ")
        {
            line = rest[end + 2..].trim_start();
            continue;
        }
        return line;
    }
}

fn strip_fn_prefix(line: &str) -> Option<&str> {
    let mut rest = line.strip_prefix("pub ")?;
    loop {
        if let Some(next) = rest.strip_prefix("const ") {
            rest = next;
        } else if let Some(next) = rest.strip_prefix("async ") {
            rest = next;
        } else if let Some(next) = rest.strip_prefix("unsafe ") {
            rest = next;
        } else if let Some(next) = rest.strip_prefix("extern \"C\" ") {
            rest = next;
        } else {
            break;
        }
    }
    rest.strip_prefix("fn ")
}

fn is_trait_impl_header(line: &str) -> bool {
    let mut depth = 0usize;
    let bytes = line.as_bytes();
    for (idx, &byte) in bytes.iter().enumerate() {
        match byte {
            b'<' | b'(' | b'[' => depth += 1,
            b'>' | b')' | b']' => depth = depth.saturating_sub(1),
            b' ' if depth == 0 && line[idx..].starts_with(" for ") => return true,
            _ => {}
        }
    }
    false
}

fn split_fn_signature(rest: &str) -> (&str, &str) {
    match find_top_level_paren(rest) {
        Some(idx) => (rest[..idx].trim(), &rest[idx + 1..]),
        None => (rest.trim(), ""),
    }
}

fn find_top_level_paren(rest: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, ch) in rest.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            '(' if depth == 0 => return Some(idx),
            _ => {}
        }
    }
    None
}

/// Returns true when a function signature's return type is `Option<...>` or
/// `Result<...>`.
fn returns_option_or_result(fn_rest: &str) -> bool {
    let Some(open) = find_top_level_paren(fn_rest) else {
        return false;
    };
    let after_open = &fn_rest[open..];
    let mut depth = 0usize;
    let mut close_idx = None;
    for (idx, ch) in after_open.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    close_idx = Some(idx);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(close) = close_idx else {
        return false;
    };
    let tail = after_open[close + 1..].trim();
    let Some(ret) = tail.strip_prefix("->") else {
        return false;
    };
    let ret = ret.trim();
    let ret_head = ret.split('<').next().unwrap_or(ret).trim();
    matches!(
        ret_head,
        "Option"
            | "core::option::Option"
            | "std::option::Option"
            | "Result"
            | "core::result::Result"
            | "std::result::Result"
    )
}

/// Returns the enclosing module name for a free function or constant path, or
/// the crate domain (with `acacia_` stripped) when exported at the crate root
/// or directly inside `pub mod script`.
fn free_item_module_home(path: &str) -> Option<String> {
    let segs = split_path_segments(path);
    if segs.len() < 2 {
        return None;
    }
    let home = if segs.len() == 2 || (segs.len() == 3 && strip_generics(segs[1]) == "script") {
        let crate_seg = strip_generics(segs[0]);
        crate_seg.strip_prefix("acacia_").unwrap_or(crate_seg)
    } else {
        strip_generics(segs[segs.len() - 2])
    };
    (!home.is_empty()).then(|| home.to_owned())
}

fn find_single_colon(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut idx = 0usize;
    while idx < bytes.len() {
        match bytes[idx] {
            b'<' | b'(' | b'[' => depth += 1,
            b'>' | b')' | b']' => depth = depth.saturating_sub(1),
            b':' if depth == 0 => {
                if idx + 1 < bytes.len() && bytes[idx + 1] == b':' {
                    idx += 2;
                    continue;
                }
                return Some(idx);
            }
            _ => {}
        }
        idx += 1;
    }
    None
}

fn strip_generics(segment: &str) -> &str {
    segment.split('<').next().unwrap_or(segment).trim()
}

pub(super) fn split_path_segments(path: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let bytes = path.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() {
        match bytes[idx] {
            b'<' | b'(' | b'[' => depth += 1,
            b'>' | b')' | b']' => depth = depth.saturating_sub(1),
            b':' if depth == 0 && idx + 1 < bytes.len() && bytes[idx + 1] == b':' => {
                segments.push(path[start..idx].trim());
                idx += 2;
                start = idx;
                continue;
            }
            _ => {}
        }
        idx += 1;
    }
    if start <= path.len() {
        segments.push(path[start..].trim());
    }
    segments
}

fn last_type_ident(rest: &str) -> Option<String> {
    let end = find_single_colon(rest).unwrap_or(rest.len());
    let head = rest[..end]
        .split(['=', '{', ';', ' ', '('])
        .next()
        .unwrap_or(rest)
        .trim();
    let segs = split_path_segments(head);
    let last = strip_generics(segs.last()?);
    (!last.is_empty()).then(|| last.to_owned())
}

fn last_ident(path: &str) -> Option<String> {
    let segs = split_path_segments(path);
    let last = strip_generics(segs.last()?);
    (!last.is_empty()).then(|| last.to_owned())
}

/// Splits `a::b::Type<T>::member<U>` into `(Type, member)` when the second-to-last
/// segment starts with an uppercase letter (a type or trait). Returns `None` for
/// module-level items like `a::b::free_fn`.
fn split_owner_and_member(path: &str) -> Option<(String, String)> {
    let segs = split_path_segments(path);
    if segs.len() < 2 {
        return None;
    }
    let owner = strip_generics(segs[segs.len() - 2]);
    let member = strip_generics(segs[segs.len() - 1]);
    if owner.is_empty() || member.is_empty() {
        return None;
    }
    let starts_upper = owner.chars().next().is_some_and(char::is_uppercase);
    starts_upper.then(|| (owner.to_owned(), member.to_owned()))
}
