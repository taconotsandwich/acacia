using Acacia.Editor.CompilerServices;

namespace Acacia.Editor;

internal sealed record EditorHookEntry(
    EditorHook Hook,
    string TypeName,
    string MethodName,
    int Order,
    Action? Run,
    Action<CodeLoadReason>? RunLoad = null,
    Action<CodeUnloadReason>? RunUnload = null
)
{
    internal void Invoke() => Run?.Invoke();

    internal void InvokeLoad(CodeLoadReason reason)
    {
        if (RunLoad is not null)
        {
            RunLoad(reason);
        }
        else
        {
            Run?.Invoke();
        }
    }

    internal void InvokeUnload(CodeUnloadReason reason)
    {
        if (RunUnload is not null)
        {
            RunUnload(reason);
        }
        else
        {
            Run?.Invoke();
        }
    }
}
