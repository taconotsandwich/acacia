using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Non-generated companion declarations for the input test helper exports,
/// kept out of <c>NativeMethods.g.cs</c> so the bindgen generator does not
/// model test-only symbols.
/// </summary>
internal static partial class NativeMethods
{
    /// <summary>
    /// Install a transient <c>World</c> with a default <c>InputResource</c> as
    /// the calling thread's script world. Returns an opaque handle for
    /// <see cref="acacia_input_test_world_uninstall"/>, or zero if a world is
    /// already set on this thread.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial ulong acacia_input_test_world_install();

    /// <summary>
    /// Clear the script world set by <see cref="acacia_input_test_world_install"/>
    /// and free it. Returns 1 on success.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial byte acacia_input_test_world_uninstall(ulong handle);
}
