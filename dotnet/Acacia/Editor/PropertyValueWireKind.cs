namespace Acacia.Editor;

/// <summary>The <c>kind</c> the editor host writes on a property value.</summary>
internal enum PropertyValueWireKind
{
    Null,
    Value,
    UInt,
    Node,
    Enum,
    Reference,
    Array,
    Table,
}
