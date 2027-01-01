//! Declares the inputs of project material shaders, whose source only reads
//! them by name.

use std::cmp::Reverse;
use std::collections::HashSet;

use crate::reserved_names::reserved_by;
use crate::wgsl_text::without_comments;
use crate::{MATERIAL_ALPHA_CUTOFF_FIELD, MATERIAL_DOUBLE_SIDED_FIELD};

const MATERIAL_UNIFORM: &str = "material";
const MATERIAL_UNIFORM_BINDING: u32 = 0;

/// The type of one input of a material shader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialInputType {
    Float,
    Vec2,
    Vec3,
    Vec4,
    Int,
    UInt,
    Texture2D,
    TextureCube,
    Texture2DArray,
}

impl MaterialInputType {
    fn wgsl(self) -> &'static str {
        match self {
            Self::Float => "f32",
            Self::Vec2 => "vec2<f32>",
            Self::Vec3 => "vec3<f32>",
            Self::Vec4 => "vec4<f32>",
            Self::Int => "i32",
            Self::UInt => "u32",
            Self::Texture2D => "texture_2d<f32>",
            Self::TextureCube => "texture_cube<f32>",
            Self::Texture2DArray => "texture_2d_array<f32>",
        }
    }

    /// The bytes a uniform member takes, or `None` for a texture.
    fn uniform_size(self) -> Option<u32> {
        match self {
            Self::Float | Self::Int | Self::UInt => Some(4),
            Self::Vec2 => Some(8),
            Self::Vec3 => Some(12),
            Self::Vec4 => Some(16),
            Self::Texture2D | Self::TextureCube | Self::Texture2DArray => None,
        }
    }
}

/// Why a name cannot name an input of a material shader.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MaterialInputError {
    #[error("material {kind} name must not be empty")]
    EmptyName { kind: &'static str },
    #[error(
        "material {kind} name '{name}' must be a shader identifier: letters, digits and single underscores, \
         not starting with a digit"
    )]
    InvalidIdentifier { kind: &'static str, name: String },
    #[error("material {kind} name '{name}' is reserved in {language}; give it another name")]
    ReservedName {
        kind: &'static str,
        name: String,
        language: &'static str,
    },
    #[error("material {kind} name '{name}' is engine-owned; give it another name")]
    EngineOwnedName { kind: &'static str, name: String },
    #[error("material {kind} '{name}' is declared more than once")]
    DuplicateName { kind: &'static str, name: String },
}

/// A material shader source that declares an input itself.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "material shader input '{name}' has @group and @binding; the engine declares every input from the \
     material's property list, so remove the declaration [{file}:{line}]"
)]
pub struct AuthoredMaterialBinding {
    pub name: String,
    pub file: String,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct UniformField {
    name: String,
    ty: MaterialInputType,
    offset: u32,
}

/// Every input of one material shader, with where each one is bound: the
/// numbers in one uniform struct, then the textures, then the samplers.
///
/// The order the inputs are listed in does not matter, so two materials that
/// list the same ones share a shader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialInputs {
    group: u32,
    fields: Vec<UniformField>,
    uniform_size: u32,
    textures: Vec<(String, MaterialInputType)>,
    samplers: Vec<String>,
}

impl MaterialInputs {
    /// The inputs of a shader whose material is bind group `group`. A surface
    /// also has the members the engine's passes read.
    pub fn new<'a>(
        group: u32,
        is_surface: bool,
        properties: impl IntoIterator<Item = (&'a str, MaterialInputType)>,
        samplers: impl IntoIterator<Item = &'a str>,
    ) -> Result<Self, MaterialInputError> {
        let mut seen = HashSet::new();
        let mut members = Vec::new();
        let mut textures = Vec::new();
        for (name, ty) in properties {
            check_name("property", name, &mut seen)?;
            match ty.uniform_size() {
                Some(size) => members.push((size, name.to_owned(), ty)),
                None => textures.push((name.to_owned(), ty)),
            }
        }
        let mut samplers = samplers
            .into_iter()
            .map(|name| check_name("sampler", name, &mut seen).map(|()| name.to_owned()))
            .collect::<Result<Vec<_>, _>>()?;
        if is_surface {
            for (name, ty) in [
                (MATERIAL_ALPHA_CUTOFF_FIELD, MaterialInputType::Float),
                (MATERIAL_DOUBLE_SIDED_FIELD, MaterialInputType::UInt),
            ] {
                members.push((4, name.to_owned(), ty));
            }
        }
        members.sort_by(|left, right| (Reverse(left.0), &left.1).cmp(&(Reverse(right.0), &right.1)));
        textures.sort_by(|left, right| left.0.cmp(&right.0));
        samplers.sort();

        let mut end = 0u32;
        let mut alignment = 4;
        let fields = members
            .into_iter()
            .map(|(size, name, ty)| {
                let align = size.next_power_of_two();
                alignment = alignment.max(align);
                let offset = end.next_multiple_of(align);
                end = offset + size;
                UniformField { name, ty, offset }
            })
            .collect();
        Ok(Self {
            group,
            fields,
            uniform_size: end.next_multiple_of(alignment),
            textures,
            samplers,
        })
    }

    pub fn group(&self) -> u32 {
        self.group
    }

    /// The size of the uniform struct, 0 without one.
    pub fn uniform_size(&self) -> u32 {
        self.uniform_size
    }

    /// The binding of the uniform struct, or `None` without one.
    pub fn uniform_binding(&self) -> Option<u32> {
        (!self.fields.is_empty()).then_some(MATERIAL_UNIFORM_BINDING)
    }

    /// Where the number `name` starts in the uniform struct.
    pub fn uniform_offset(&self, name: &str) -> Option<u32> {
        self.fields
            .iter()
            .find(|field| field.name == name)
            .map(|field| field.offset)
    }

    pub fn texture_binding(&self, name: &str) -> Option<u32> {
        let index = self.textures.iter().position(|(texture, _)| texture == name)?;
        Some(MATERIAL_UNIFORM_BINDING + 1 + index as u32)
    }

    pub fn sampler_binding(&self, name: &str) -> Option<u32> {
        let index = self.samplers.iter().position(|sampler| sampler == name)?;
        Some(MATERIAL_UNIFORM_BINDING + 1 + (self.textures.len() + index) as u32)
    }

    /// `source` followed by the WGSL that declares the inputs. Every line of
    /// `source` keeps its number, so errors still point at it.
    pub fn declare_after(&self, source: &str) -> String {
        let Self { group, .. } = self;
        let mut wgsl = format!("{source}\n");
        if !self.fields.is_empty() {
            wgsl.push_str("struct AcaciaMaterial {\n");
            for field in &self.fields {
                wgsl.push_str(&format!("    {}: {},\n", field.name, field.ty.wgsl()));
            }
            wgsl.push_str(&format!(
                "}};\n@group({group}) @binding({MATERIAL_UNIFORM_BINDING}) \
                 var<uniform> {MATERIAL_UNIFORM}: AcaciaMaterial;\n"
            ));
        }
        let textures = self.textures.iter().map(|(name, ty)| (name, ty.wgsl()));
        let samplers = self.samplers.iter().map(|name| (name, "sampler"));
        for (binding, (name, ty)) in (MATERIAL_UNIFORM_BINDING + 1..).zip(textures.chain(samplers)) {
            wgsl.push_str(&format!("@group({group}) @binding({binding}) var {name}: {ty};\n"));
        }
        wgsl
    }
}

/// Whether the engine keeps `name` for itself in material shaders.
pub(crate) fn is_engine_owned(name: &str) -> bool {
    name == MATERIAL_UNIFORM
        || ["_acacia_", "acacia_", "Acacia"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

fn check_name(kind: &'static str, name: &str, seen: &mut HashSet<String>) -> Result<(), MaterialInputError> {
    if name.is_empty() {
        return Err(MaterialInputError::EmptyName { kind });
    }
    let name = name.to_owned();
    let starts_well = name.starts_with(|first: char| first == '_' || first.is_ascii_alphabetic());
    let is_identifier = name.chars().all(|c| c == '_' || c.is_ascii_alphanumeric());
    if !starts_well || !is_identifier || name == "_" || name.contains("__") {
        return Err(MaterialInputError::InvalidIdentifier { kind, name });
    }
    if is_engine_owned(&name) {
        return Err(MaterialInputError::EngineOwnedName { kind, name });
    }
    if let Some(language) = reserved_by(&name) {
        return Err(MaterialInputError::ReservedName { kind, name, language });
    }
    if !seen.insert(name.clone()) {
        return Err(MaterialInputError::DuplicateName { kind, name });
    }
    Ok(())
}

/// Refuse a `@group` or `@binding` in `source`, the text of the project file
/// `file` of a material shader, in every branch of its `#ifdef`s.
pub fn refuse_authored_material_bindings(file: &str, source: &str) -> Result<(), AuthoredMaterialBinding> {
    let code = without_comments(source);
    let is_identifier = |c: char| c == '_' || c.is_ascii_alphanumeric();
    let authored = code.match_indices('@').find(|(at, _)| {
        let attribute = code[at + 1..].trim_start();
        let name = &attribute[..attribute.find(|c| !is_identifier(c)).unwrap_or(attribute.len())];
        matches!(name, "group" | "binding")
    });
    let Some((at, _)) = authored else {
        return Ok(());
    };
    let declaration = code[at..].split(';').next().unwrap_or_default();
    let name = declaration
        .split_once(':')
        .map_or(declaration, |(variable, _)| variable)
        .rsplit(|c| !is_identifier(c))
        .find(|word| !word.is_empty())
        .unwrap_or_default();
    Err(AuthoredMaterialBinding {
        name: name.to_owned(),
        file: file.to_owned(),
        line: source[..at].matches('\n').count() as u32 + 1,
    })
}

#[cfg(test)]
#[path = "tests/material_inputs.rs"]
mod tests;
