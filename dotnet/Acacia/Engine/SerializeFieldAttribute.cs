namespace Acacia.Engine;

/// <summary>Marks a private or internal field as an ECS-backed serialized field.</summary>
[AttributeUsage(AttributeTargets.Field)]
[NoRustTwin("Rust marks serialized fields with the field attribute.")]
public sealed class SerializeFieldAttribute : Attribute { }
