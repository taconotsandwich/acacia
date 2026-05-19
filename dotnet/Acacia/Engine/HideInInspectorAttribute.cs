namespace Acacia.Engine;

/// <summary>Prevents a public field from being displayed in the inspector.</summary>
[AttributeUsage(AttributeTargets.Field | AttributeTargets.Property)]
public sealed class HideInInspectorAttribute : Attribute { }
