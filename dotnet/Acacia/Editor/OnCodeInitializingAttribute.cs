namespace Acacia.Editor;

/// <summary>
/// Runs after window fields are restored, before editor objects are enabled.
/// The static method may take no parameters or a single
/// <see cref="CodeLoadReason"/> parameter.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeInitializingAttribute : Attribute { }
