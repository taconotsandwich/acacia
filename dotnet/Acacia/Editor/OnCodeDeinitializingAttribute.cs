namespace Acacia.Editor;

/// <summary>Runs before the old editor code is disabled for a reload or shutdown.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeDeinitializingAttribute : Attribute { }
