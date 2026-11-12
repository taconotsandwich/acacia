//! Pins every persistence `FieldType` tag. The C# cross-check in
//! `dotnet/Acacia/Engine/Tests/SerializationGoldenTests.Tags.cs` asserts the
//! same value per tag, so a disagreement names the tag.

use super::*;

#[test]
fn field_type_tags_have_their_pinned_values() {
    let pinned = [
        (FieldType::Bool, 0),
        (FieldType::Int32, 1),
        (FieldType::Int64, 2),
        (FieldType::Float32, 3),
        (FieldType::Float64, 4),
        (FieldType::String, 5),
        (FieldType::Enum, 6),
        (FieldType::Array, 7),
        (FieldType::Object, 8),
    ];
    for (field_type, tag) in pinned {
        assert_eq!(field_type as u8, tag, "{field_type:?} moved");
        assert_eq!(FieldType::try_from(tag).unwrap(), field_type);
    }
}
