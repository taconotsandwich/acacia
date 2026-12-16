namespace Acacia.Editor;

/// <summary>Runs after window fields are restored, before editor objects are enabled.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeInitializingAttribute : Attribute { }
