namespace Acacia.Editor;

/// <summary>Runs when the editor is about to leave edit mode to enter Play.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnExitingEditModeAttribute : Attribute { }
