namespace Acacia.Engine;

/// <summary>Prevents a public field from being displayed in the inspector.</summary>
[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
[NoRustTwin("Rust spells this as the hide argument of the field attribute.")]
public sealed class HideInInspectorAttribute : Attribute { }
