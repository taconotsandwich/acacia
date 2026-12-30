namespace Acacia.Editor;

/// <summary>
/// Runs after editor objects are disabled and window fields are captured,
/// before the code unloads. The static method may take no parameters or a
/// single <see cref="CodeUnloadReason"/> parameter.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeUnloadingAttribute : Attribute { }
