namespace Acacia.Editor;

/// <summary>Runs once the new editor assemblies are loaded, before window fields are restored.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeLoadedAttribute : Attribute { }
