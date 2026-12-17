using System.Runtime.InteropServices;

namespace Acacia.Editor;

internal static partial class EditorPluginBootstrap
{
    private static GCHandle _disabledCommandsHandle;

    /// <summary>
    /// Run the loaded session's <c>[MenuItem(Validate = true)]</c> validators
    /// and write the ids of the commands they disable as a JSON array. The
    /// buffer stays pinned for the native caller until the next call.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupDisabledCommands))]
    public static unsafe int ReadStartupDisabledCommands(byte** resultJsonPtr, int* resultJsonLen)
    {
        IReadOnlyList<string> disabled = Array.Empty<string>();
        byte none = 0;
        var code = WithStartupSession(&none, 0, (session, _) => disabled = session.DisabledCommands());
        if (code == 0)
        {
            PinJson(ref _disabledCommandsHandle, disabled, resultJsonPtr, resultJsonLen);
        }

        return code;
    }
}
