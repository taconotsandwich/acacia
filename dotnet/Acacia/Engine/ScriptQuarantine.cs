using System;
using System.Collections.Generic;
using System.Text;

namespace Acacia.Engine;

/// <summary>
/// The script types the engine's last registration commit refused to register.
///
/// A quarantined type is dropped from the native script registry but its
/// managed factory survives in this process, so the host must not create an
/// instance for it: the resulting instance would carry a script type id the
/// engine no longer knows, which native play-enter validation treats as a fatal
/// registry-identity mismatch rather than the recoverable missing-factory case.
/// Reading the inventory here lets play-enter omit the script instead, which is
/// the lane that warns once and keeps the authored fields for the reload that
/// repairs the type.
///
/// The reason each type was refused is already reported by the engine under the
/// <c>ACACIA_SCRIPT_QUARANTINED_TYPE</c> diagnostic, so only names are read.
/// </summary>
internal static class ScriptQuarantine
{
    private static readonly HashSet<string> Empty = new(StringComparer.Ordinal);

    /// <summary>
    /// Query the engine for the quarantined script names. Hosts without the
    /// native registration FFI (managed-only test hosts, the browser bridge)
    /// have no engine registry to contradict, so they report nothing and skip
    /// nothing.
    /// </summary>
    internal static IReadOnlySet<string> QuarantinedScriptNames()
    {
        if (!NativeLibraryResolver.MainProgramHasNativeRegistrationFfi)
            return Empty;

        int count = NativeMethods.acacia_script_quarantine_count();
        if (count <= 0)
            return Empty;

        var names = new HashSet<string>(count, StringComparer.Ordinal);
        for (int index = 0; index < count; index++)
        {
            string? name = ReadName(index);
            if (name != null)
                names.Add(name);
        }

        return names.Count == 0 ? Empty : names;
    }

    /// <summary>
    /// Two-call native round trip: probe for the required byte length, then fill
    /// a buffer of exactly that size. Returns null for an absent entry or any
    /// violation of the native length contract.
    /// </summary>
    private static unsafe string? ReadName(int index)
    {
        int required = NativeMethods.acacia_script_quarantine_get_name(index, IntPtr.Zero, 0);
        if (required >= 0)
            return null;
        if (required == int.MinValue)
            return null;

        byte[] bytes = new byte[-required];
        fixed (byte* ptr = bytes)
        {
            int written = NativeMethods.acacia_script_quarantine_get_name(
                index, (IntPtr)ptr, bytes.Length);
            if (written <= 0 || written > bytes.Length)
                return null;
            return Encoding.UTF8.GetString(bytes, 0, written);
        }
    }
}
