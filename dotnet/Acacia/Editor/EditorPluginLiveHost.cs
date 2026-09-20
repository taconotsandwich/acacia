using System.Runtime.InteropServices;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static nint startupHostCallback;

    [UnmanagedCallersOnly(EntryPoint = nameof(BindStartupHost))]
    public static void BindStartupHost(nint callback) => startupHostCallback = callback;
}
