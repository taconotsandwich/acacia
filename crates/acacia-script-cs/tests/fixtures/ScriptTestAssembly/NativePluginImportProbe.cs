using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine;

namespace ScriptTestAssembly;

/// <summary>
/// Calls the acacia-dylib <c>test-plugin</c> fixture from a game script, both with
/// hand-written imports and through its generated bindings, so each resolves through
/// whatever the host registered for the plugin. Also reads back the error the plugin
/// reports through the engine.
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
    public int GeneratedValue;
    public int ErrorRead;

    /// <summary>
    /// Calls the plugin's <c>add</c> for a host that reaches this assembly directly
    /// rather than through a script, as a packaged player does. Returns
    /// <see cref="int.MinValue"/> when the import does not resolve.
    /// </summary>
    [UnmanagedCallersOnly]
    public static int AddFromHost(int a, int b)
    {
        try
        {
            return add(a, b);
        }
        catch (System.DllNotFoundException)
        {
            return int.MinValue;
        }
    }

    public void Awake()
    {
        Sum = add(2, 3);
        GeneratedValue = TestPluginBindings.add(TestPluginBindings.get_value(), 1);
        ErrorRead = record_error() == -1
            && PluginError.GetLastError("test_plugin") == "test-plugin failure"
            ? 1
            : 0;
    }
}
