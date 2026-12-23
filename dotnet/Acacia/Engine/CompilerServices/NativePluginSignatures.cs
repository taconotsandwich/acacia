using System.ComponentModel;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Checks a native plugin's generated bindings against the plugin they call. The
/// bindings register each function's signature from the plugin's API file, and the
/// engine refuses to bind their imports while the plugin exports any of those
/// functions with another signature, or with none.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class NativePluginSignatures
{
    private static readonly object Gate = new();

    // Weak in the assembly, so a collectible script assembly's registrations
    // don't keep it alive.
    private static readonly ConditionalWeakTable<Assembly, Dictionary<string, List<Expected>>> Required = new();

    private static IntPtr _hostCheck;

    private readonly record struct Expected(string Plugin, string Function, string Signature);

    /// <summary>
    /// Registers what <paramref name="assembly"/>'s imports of
    /// <paramref name="library"/> expect of the plugin named
    /// <paramref name="plugin"/>: each function and its signature. Generated
    /// bindings call this from a module initializer.
    /// </summary>
    public static void Require(
        Assembly assembly,
        string library,
        string plugin,
        params (string Function, string Signature)[] signatures
    )
    {
        lock (Gate)
        {
            var libraries = Required.GetOrCreateValue(assembly);
            if (!libraries.TryGetValue(library, out var expected))
                libraries[library] = expected = [];
            foreach (var (function, signature) in signatures)
            {
                var entry = new Expected(plugin, function, signature);
                if (!expected.Contains(entry))
                    expected.Add(entry);
            }
        }
        NativeLibraryResolver.EnsureInstalledFor(assembly);
    }

    /// <summary>
    /// Check signatures through <paramref name="check"/>, for a host that does not
    /// export the engine's symbols: the editor.
    /// </summary>
    internal static unsafe void BindHost(
        delegate* unmanaged[Cdecl]<byte*, nuint, byte*, nuint, byte*, nuint, int> check
    ) => _hostCheck = (IntPtr)check;

    /// <summary>
    /// Throws unless the plugin behind <paramref name="library"/> exports every
    /// function <paramref name="assembly"/> registered for it, each with the
    /// registered signature. The resolver calls this before it binds an import.
    /// </summary>
    internal static void Verify(Assembly assembly, string library)
    {
        Expected[] expected;
        lock (Gate)
        {
            if (
                !Required.TryGetValue(assembly, out var libraries)
                || !libraries.TryGetValue(library, out var registered)
            )
            {
                return;
            }
            expected = [.. registered];
        }

        IntPtr check = CheckFunction();
        if (check == IntPtr.Zero)
        {
            throw new InvalidOperationException(
                $"The bindings for native plugin `{library}` can't be checked against it: "
                    + "this process has no plugin host to ask for its signatures."
            );
        }
        foreach (var entry in expected)
        {
            if (!Matches(check, entry))
            {
                throw new InvalidOperationException(
                    PluginError.ReadLastError()
                        ?? $"Native plugin `{entry.Plugin}` doesn't export `{entry.Function}` as `{entry.Signature}`."
                );
            }
        }
    }

    private static IntPtr CheckFunction()
    {
        if (_hostCheck != IntPtr.Zero)
            return _hostCheck;
        IntPtr engine = NativeLibraryResolver.EngineLibraryHandle();
        return
            engine != IntPtr.Zero && NativeLibrary.TryGetExport(engine, "acacia_plugin_check_export", out IntPtr export)
            ? export
            : IntPtr.Zero;
    }

    private static unsafe bool Matches(IntPtr check, Expected entry)
    {
        byte[] plugin = Encoding.UTF8.GetBytes(entry.Plugin);
        byte[] function = Encoding.UTF8.GetBytes(entry.Function);
        byte[] signature = Encoding.UTF8.GetBytes(entry.Signature);
        var call = (delegate* unmanaged[Cdecl]<byte*, nuint, byte*, nuint, byte*, nuint, int>)check;
        fixed (byte* pluginBytes = plugin)
        fixed (byte* functionBytes = function)
        fixed (byte* signatureBytes = signature)
        {
            return call(
                    pluginBytes,
                    (nuint)plugin.Length,
                    functionBytes,
                    (nuint)function.Length,
                    signatureBytes,
                    (nuint)signature.Length
                ) == 0;
        }
    }
}
