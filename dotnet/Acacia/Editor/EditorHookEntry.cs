namespace Acacia.Editor;

internal sealed record EditorHookEntry(EditorHook Hook, string TypeName, string MethodName, int Order, Action Run);
