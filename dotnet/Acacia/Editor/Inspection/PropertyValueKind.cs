namespace Acacia.Editor.Inspection;

/// <summary>
/// What a <see cref="PropertyValue"/> holds. A kind a field can have carries the name it has in
/// <see cref="InspectorFieldKind"/>.
/// </summary>
public enum PropertyValueKind
{
    Null,
    Bool,
    Int,
    UInt,
    Float,
    String,
    Vector2,
    Vector3,
    Vector4,
    Quaternion,
    Color,
    Length,
    Enum,
    Node,
    Asset,
    Id,
    Reference,
    Array,
    Table,
}
