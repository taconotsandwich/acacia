namespace Acacia.Editor;

/// <summary>
/// Runs before the old editor code is disabled for a reload or shutdown. The
/// static method may take no parameters or a single
/// <see cref="CodeUnloadReason"/> parameter.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeDeinitializingAttribute : Attribute { }
