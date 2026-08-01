using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Non-generated companion declarations for the script-quarantine inventory
/// exports. The inventory is a host-integration query -- the managed host
/// asking the engine which script types its last registration commit refused --
/// so it is not part of the modelled scripting data plane and lives outside
/// <c>NativeMethods.g.cs</c>. Look-up via the standard <c>acacia_ffi</c> name so
/// the existing <see cref="NativeLibraryResolver"/> routes them to the main
/// program handle; callers must gate on
/// <see cref="NativeLibraryResolver.MainProgramHasNativeRegistrationFfi"/>.
/// </summary>
internal static partial class NativeMethods
{
    /// <summary>
    /// Number of script types the last registration commit quarantined, or -1
    /// when no world is bound to the calling thread.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial int acacia_script_quarantine_count();

    /// <summary>
    /// Copy the quarantined script name at <paramref name="index"/>. Returns the
    /// UTF-8 byte count written, 0 when the index is out of range, the negated
    /// required length when the buffer is null or too small, and
    /// <see cref="int.MinValue"/> when no world is bound.
    /// </summary>
    [LibraryImport("acacia_ffi")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial int acacia_script_quarantine_get_name(
        int index,
        IntPtr outBuf,
        int bufLen);
}
