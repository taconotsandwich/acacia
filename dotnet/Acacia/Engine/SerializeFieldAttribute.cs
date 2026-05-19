namespace Acacia.Engine;

/// <summary>Marks a private or internal field as an ECS-backed serialized field.</summary>
[AttributeUsage(AttributeTargets.Field)]
public sealed class SerializeFieldAttribute : Attribute { }
