namespace Acacia.Engine;

/// <summary>
/// Earlier names that stored trees may still use. On a field: old field names, whose stored
/// key fills the field when the current name is not stored. On a class or struct: old full
/// names (<c>Game.OldName</c>, without type arguments), read as this type wherever a type
/// name is stored, and their last segment as a short name in a data asset's <c>type</c>
/// key. On an enum member: old member names.
/// </summary>
[AttributeUsage(
    AttributeTargets.Field | AttributeTargets.Class | AttributeTargets.Struct | AttributeTargets.Enum,
    AllowMultiple = false,
    Inherited = false
)]
[NoRustTwin("Rust spells this as the formerly argument of the field attribute.")]
public sealed class FormerlyNamedAttribute(params string[] names) : Attribute
{
    /// <summary>The earlier names, in the order a read tries them.</summary>
    public IReadOnlyList<string> Names { get; } = names;
}
