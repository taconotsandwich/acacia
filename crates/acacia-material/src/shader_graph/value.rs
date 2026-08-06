use acacia_core::Color;
use acacia_render::material::MaterialPropertyKind;
use acacia_shader::ShaderGraphPropertyType;
use acacia_value::Value;
use glam::{Vec2, Vec3, Vec4};

pub(super) fn encode_property(
    value: &Value,
    name: &str,
    property_type: ShaderGraphPropertyType,
) -> Result<Vec<u8>, String> {
    let kind = match property_type {
        ShaderGraphPropertyType::Float => MaterialPropertyKind::Float,
        ShaderGraphPropertyType::Vec2 => MaterialPropertyKind::Vec2,
        ShaderGraphPropertyType::Vec3 => MaterialPropertyKind::Vec3,
        ShaderGraphPropertyType::Vec4 => MaterialPropertyKind::Vec4,
        ShaderGraphPropertyType::Color => MaterialPropertyKind::Color,
        ShaderGraphPropertyType::Texture2D => {
            return Err(format!("shader graph property '{name}' is a texture; use set_texture"));
        }
    };

    let normalized;
    let value = match (kind, value) {
        (MaterialPropertyKind::Float, Value::Int(value)) => {
            normalized = Value::from_f32(*value as f32);
            &normalized
        }
        (_, Value::List(values)) if kind != MaterialPropertyKind::Float => {
            let expected = kind.uniform_word_count().expect("validated uniform kind");
            if values.len() != expected {
                return Err(format!(
                    "shader graph property '{name}' requires {expected} values, found {}",
                    values.len()
                ));
            }
            let mut components = [0.0; 4];
            for (component, value) in components.iter_mut().zip(values) {
                *component = match value {
                    Value::Int(value) => *value as f32,
                    _ => value.as_finite_f32().ok_or_else(|| {
                        format!("shader graph property '{name}' requires finite numeric values in f32 range")
                    })?,
                };
            }
            let [x, y, z, w] = components;
            normalized = match kind {
                MaterialPropertyKind::Vec2 => Value::Vec2(Vec2::new(x, y)),
                MaterialPropertyKind::Vec3 => Value::Vec3(Vec3::new(x, y, z)),
                MaterialPropertyKind::Vec4 => Value::Vec4(Vec4::new(x, y, z, w)),
                MaterialPropertyKind::Color => Value::Color(Color::new(x, y, z, w)),
                _ => unreachable!("shader graph reflection only exposes numeric vectors and color here"),
            };
            &normalized
        }
        _ => value,
    };

    let (words, count) = kind
        .pack_uniform_words(value)
        .map_err(|error| format!("shader graph property '{name}': {error}"))?;
    Ok(words[..count].iter().flat_map(|word| word.to_le_bytes()).collect())
}
