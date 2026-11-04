using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine;

namespace ScriptTestAssembly;

/// <summary>
/// Calls the acacia-dylib <c>test-plugin</c> fixture from a game script, so the
/// import resolves through whatever the host registered for the plugin, and reads
/// back the error the plugin reports through the engine.
/// </summary>
public partial class NativePluginImportProbe : AcaciaScript, IAwake
{
    [LibraryImport("test_plugin")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int add(int a, int b);

    [LibraryImport("test_plugin")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int record_error();

    public int Sum;
    public int ErrorRead;

    public void Awake()
    {
        Sum = add(2, 3);
        ErrorRead = record_error() == -1
            && PluginError.GetLastError("test_plugin") == "test-plugin failure"
            ? 1
            : 0;
    }
}
