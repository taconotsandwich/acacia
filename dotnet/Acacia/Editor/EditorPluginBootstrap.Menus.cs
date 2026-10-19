using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
{
    private static GCHandle disabledCommandsHandle;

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
        if (code != 0)
        {
            return code;
        }

        if (disabledCommandsHandle.IsAllocated)
        {
            disabledCommandsHandle.Free();
        }

        var bytes = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(disabled, JsonOptions));
        disabledCommandsHandle = GCHandle.Alloc(bytes, GCHandleType.Pinned);
        *resultJsonPtr = (byte*)disabledCommandsHandle.AddrOfPinnedObject();
        *resultJsonLen = bytes.Length;
        return 0;
    }
}
