namespace Acacia.Editor;

/// <summary>Runs once the editor is back in edit mode after Play.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnEnteringEditModeAttribute : Attribute { }
