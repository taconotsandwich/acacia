namespace Acacia.Editor;

/// <summary>
/// Runs once the new editor assemblies are loaded, before window fields are
/// restored. The static method may take no parameters or a single
/// <see cref="CodeLoadReason"/> parameter.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeLoadedAttribute : Attribute { }
