using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;

namespace ScriptTestAssembly;

/// <summary>
/// Calls the acacia-dylib <c>test-plugin</c> fixture from a game script, both with
/// hand-written imports and through its generated bindings, so each resolves through
/// whatever the host registered for the plugin. Also reads back the error the plugin
/// reports through the engine, and checks that the engine refuses bindings from
/// another version of the plugin's API file.
/// </summary>
public partial class NativePluginImportProbe : AcaciaScript, IAwake
{
    [LibraryImport("test_plugin")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int add(int a, int b);

    [LibraryImport("test_plugin")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int record_error();

    // Bindings from another version of the plugin's API file, under an import key
    // of their own so the check refuses only them.
    [LibraryImport(MismatchedLibrary, EntryPoint = "add")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial long mismatched_add(int a, int b);

    // A distinct logical import cannot resolve through Windows' loaded-DLL
    // basename lookup or a P/Invoke stub exercised by the editor Play probe.
    [LibraryImport("test_plugin_player_context", EntryPoint = "add")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int add_from_host(int a, int b);

    private const string MismatchedLibrary = "test_plugin_mismatched";

    public int Sum;
    public int GeneratedValue;
    public int ErrorRead;
    public int MismatchRefused;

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
            return add_from_host(a, b);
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

        NativePluginSignatures.Require(
            typeof(NativePluginImportProbe).Assembly,
            MismatchedLibrary,
            "test_plugin",
            ("add", "i64(i32,i32)"));
        try
        {
            mismatched_add(2, 3);
        }
        catch (System.InvalidOperationException error)
            when (error.Message.Contains("call it as `i64(i32,i32)`"))
        {
            MismatchRefused = 1;
        }
    }
}
