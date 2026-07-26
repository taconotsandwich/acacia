// End-to-end P/Invoke integration test for native plugins.
//
// Proves that a C# native import declared in THIS (test) assembly resolves to
// a real Rust plugin cdylib through `NativeLibraryResolver` and returns the
// correct value. The fixture is the `test-plugin` cdylib under
// crates/acacia-dylib/tests/fixtures/test-plugin (manifest name
// `test_plugin`), which exports `add(i32, i32) -> i32` returning a + b.
//
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class NativePluginPInvokeTests
{
    private const string PluginName = "test_plugin";

    // The import lives in this test assembly, NOT in Acacia.Engine.
    // `NativeLibrary.SetDllImportResolver` is per-assembly, so the engine's
    // own resolver does not cover this declaration -- the test must call
    // `EnsureInstalledFor(thisAssembly)` for it to resolve. Production user
    // game/script assemblies need the same wiring, supplied via a
    // source-generated module initializer (C7 follow-up).
    [LibraryImport(PluginName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int add(int a, int b);

    [Fact]
    public void LibraryImport_IntoRustPlugin_ReturnsSum()
    {
        if (!NativePluginFixture.TryPrepare(
            "native-plugin.add",
            "test-plugin",
            PluginName,
            out string dylibPath))
        {
            return;
        }

        NativeLibraryResolver.RegisterPluginLibrary(PluginName, dylibPath);
        NativeLibraryResolver.EnsureInstalledFor(typeof(NativePluginPInvokeTests).Assembly);

        Assert.Equal(5, add(2, 3));
    }

    [Fact]
    public void EnsureInstalledFor_IsIdempotent()
    {
        var assembly = typeof(NativePluginPInvokeTests).Assembly;

        // SetDllImportResolver throws if called twice for the same assembly;
        // EnsureInstalledFor must guard against that.
        NativeLibraryResolver.EnsureInstalledFor(assembly);
        NativeLibraryResolver.EnsureInstalledFor(assembly);
    }

    [Fact]
    public void EnsureInstalledFor_DoesNotRootCollectibleAssemblies()
    {
        WeakReference assembly = InstallResolverOnCollectibleAssembly();
        for (int attempt = 0; attempt < 10 && assembly.IsAlive; attempt++)
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
        }
        Assert.False(assembly.IsAlive);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference InstallResolverOnCollectibleAssembly()
    {
        var context = new AssemblyLoadContext(
            $"AcaciaResolverCollectibleTest{Guid.NewGuid():N}",
            isCollectible: true);
        Assembly assembly = context.LoadFromAssemblyPath(
            typeof(NativePluginPInvokeTests).Assembly.Location);
        NativeLibraryResolver.EnsureInstalledFor(assembly);
        var weakContext = new WeakReference(context);
        context.Unload();
        return weakContext;
    }

}
