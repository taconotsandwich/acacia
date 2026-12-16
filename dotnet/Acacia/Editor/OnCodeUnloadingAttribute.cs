namespace Acacia.Editor;

/// <summary>Runs after editor objects are disabled and window fields are captured, before the code unloads.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeUnloadingAttribute : Attribute { }
