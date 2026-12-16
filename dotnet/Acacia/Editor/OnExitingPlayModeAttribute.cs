namespace Acacia.Editor;

/// <summary>Runs when the editor is about to leave Play.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnExitingPlayModeAttribute : Attribute { }
