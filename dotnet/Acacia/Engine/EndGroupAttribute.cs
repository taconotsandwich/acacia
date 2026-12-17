namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
[NoRustTwin("Rust spells this as the end_group argument of the field attribute.")]
public sealed class EndGroupAttribute : Attribute { }
