//! The `#[script]` arguments that say how the editor presents a script: where
//! it sits in the Add Component menu (`menu`, `menu_order`, `hide_in_menu`),
//! its documentation page (`help_url`), its icon (`icon`) and whether a
//! viewport click on a descendant selects it first (`selection_base`). Nothing
//! at runtime reads them; the editor lowers them into the script's component
//! descriptor. The C# generator applies the same rules to `[AddComponentMenu]`,
//! `[HideInAddComponentMenu]`, `[HelpURL]`, `[Icon]` and `[SelectionBase]`.

use quote::ToTokens;
use syn::{Meta, Path};

use super::int_literal;

/// How the editor presents a script.
#[derive(Default)]
pub struct Presentation {
    /// The authored `menu` path; `None` leaves the script under its type name
    /// in the Scripting group.
    pub menu: Option<syn::LitStr>,
    /// The authored `menu_order`, `0` when absent: lower sorts first within
    /// its group.
    pub menu_order: i32,
    /// `hide_in_menu`: the script is left out of the menu but still attaches,
    /// serializes and shows in the inspector.
    pub hide_in_menu: bool,
    /// The authored `help_url`: the script's documentation page.
    pub help_url: Option<syn::LitStr>,
    /// An editor icon constant or a project asset path.
    pub icon: Option<syn::Expr>,
    /// `selection_base`: a viewport click on a node under the script's node
    /// selects that node first.
    pub selection_base: bool,
}

/// The presentation arguments of one `#[script(...)]`, gathered in any order.
#[derive(Default)]
pub(super) struct PresentationArgs {
    presentation: Presentation,
    menu_order: Option<i32>,
    hide_in_menu: Option<Path>,
}

impl PresentationArgs {
    /// Take `meta` when it is a presentation argument; `Ok(false)` leaves it to
    /// the caller.
    pub(super) fn accept(&mut self, meta: &Meta) -> syn::Result<bool> {
        let presentation = &mut self.presentation;
        match meta {
            Meta::NameValue(value) if value.path.is_ident("menu") => {
                let path = string_argument(
                    value,
                    presentation.menu.is_some(),
                    "`menu` takes a string, e.g. `menu = \"Gameplay/Health\"`",
                )?;
                if let Some(reason) = menu_path_error(&path.value()) {
                    return Err(syn::Error::new_spanned(
                        path,
                        format!("`menu` path is invalid: {reason}"),
                    ));
                }
                presentation.menu = Some(path);
            }
            Meta::NameValue(value) if value.path.is_ident("menu_order") => {
                if self.menu_order.is_some() {
                    return Err(duplicate(&value.path));
                }
                self.menu_order = Some(int_literal(
                    &value.value,
                    "`menu_order` takes one integer literal, e.g. `menu_order = 10`",
                    "`menu_order`",
                )?);
            }
            Meta::Path(path) if path.is_ident("hide_in_menu") => {
                if self.hide_in_menu.is_some() {
                    return Err(duplicate(path));
                }
                self.hide_in_menu = Some(path.clone());
            }
            Meta::NameValue(value) if value.path.is_ident("help_url") => {
                let url = string_argument(
                    value,
                    presentation.help_url.is_some(),
                    "`help_url` takes a string, e.g. `help_url = \"https://example.com/docs\"`",
                )?;
                if !is_absolute_http_url(&url.value()) {
                    return Err(syn::Error::new_spanned(
                        url,
                        "`help_url` must be an absolute http:// or https:// URL with a host and \
                         no whitespace",
                    ));
                }
                presentation.help_url = Some(url);
            }
            Meta::NameValue(value) if value.path.is_ident("icon") => {
                if presentation.icon.is_some() {
                    return Err(duplicate(&value.path));
                }
                match &value.value {
                    syn::Expr::Path(_) => {}
                    syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(path),
                        ..
                    }) => {
                        let icon = path.value();
                        if acacia_api_desc::EditorIcons::name(&icon).is_none() {
                            if let Some(reason) = project_asset_path_error(&icon) {
                                return Err(syn::Error::new_spanned(
                                    path,
                                    format!(
                                        "`icon` is not a project asset path or editor icon: {reason}"
                                    ),
                                ));
                            }
                        }
                    }
                    _ => {
                        return Err(syn::Error::new_spanned(
                            value,
                            "`icon` takes a string or EditorIcons constant",
                        ));
                    }
                }
                presentation.icon = Some(value.value.clone());
            }
            Meta::Path(path) if path.is_ident("selection_base") => {
                if presentation.selection_base {
                    return Err(duplicate(path));
                }
                presentation.selection_base = true;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The gathered presentation. A script left out of the menu cannot also
    /// name a place in it.
    pub(super) fn finish(self) -> syn::Result<Presentation> {
        let mut presentation = self.presentation;
        if let Some(hide) = self.hide_in_menu {
            if presentation.menu.is_some() {
                return Err(syn::Error::new_spanned(
                    hide,
                    "`hide_in_menu` leaves the script out of the Add Component menu, so it \
                     cannot also name a `menu` path",
                ));
            }
            presentation.hide_in_menu = true;
        }
        presentation.menu_order = self.menu_order.unwrap_or(0);
        Ok(presentation)
    }
}

fn duplicate(path: &Path) -> syn::Error {
    let name = path.to_token_stream().to_string();
    syn::Error::new_spanned(path, format!("duplicate `{name}`"))
}

/// The string `value` assigns. `usage` is the error for any other value.
fn string_argument(
    value: &syn::MetaNameValue,
    repeated: bool,
    usage: &str,
) -> syn::Result<syn::LitStr> {
    if repeated {
        return Err(duplicate(&value.path));
    }
    match &value.value {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(text),
            ..
        }) => Ok(text.clone()),
        _ => Err(syn::Error::new_spanned(value, usage)),
    }
}

/// Why `path` is not an Add Component menu path (one or more `/`-separated
/// segments, each nonempty and unpadded), or `None` when it is one.
fn menu_path_error(path: &str) -> Option<&'static str> {
    if path.split('/').any(|segment| segment.trim().is_empty()) {
        return Some("every `/`-separated segment must be nonempty");
    }
    if path.split('/').any(|segment| segment.trim() != segment) {
        return Some("segments must not start or end with whitespace");
    }
    None
}

/// Whether `url` is `http://` or `https://` followed by a host, with no
/// whitespace or control character. The component descriptor applies the same
/// rule when the editor loads it.
fn is_absolute_http_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    host_end > 0 && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Why `path` is not a project asset path (`assets/` then one or more
/// segments, forward slashes, no `.` or `..`), or `None` when it is one. The
/// component descriptor applies the same rule; whether the asset exists is
/// checked when the editor loads the script.
pub(crate) fn project_asset_path_error(path: &str) -> Option<&'static str> {
    if path
        .chars()
        .any(|c| (c.is_whitespace() && c != ' ') || c.is_control())
        || path.trim() != path
    {
        return Some("it has padding or control characters");
    }
    if path.contains('\\') {
        return Some("it must use forward slashes");
    }
    let Some(rest) = path.strip_prefix("assets/") else {
        return Some("it must start with assets/");
    };
    if rest
        .split('/')
        .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Some("it must name a file without empty, . or .. segments");
    }
    None
}
