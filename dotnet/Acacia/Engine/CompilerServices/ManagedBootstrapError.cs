using System.ComponentModel;
#if !ACACIA_BROWSER
using System.Text;
#endif

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Why the generated managed bootstrap failed, kept for the managed loader and
/// handed to the native host, which reads it once the bootstrap returns a
/// failure code. Public API consumed by source-generated bootstrap code in user
/// assemblies.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class ManagedBootstrapError
{
    private static string? _message;

    /// <summary>Records <paramref name="message"/> as the bootstrap failure.</summary>
    public static void Report(string message)
    {
        _message = message;

#if !ACACIA_BROWSER
        try
        {
            var bytes = Encoding.UTF8.GetBytes(message);
            unsafe
            {
                fixed (byte* ptr = bytes)
                {
                    NativeMethods.acacia_managed_report_bootstrap_error((IntPtr)ptr, bytes.Length);
                }
            }
        }
        catch (DllNotFoundException)
        {
            // Callers report from a catch block reached through
            // [UnmanagedCallersOnly]; an escaping exception there aborts the
            // process and loses the original error. A managed-only host has
            // no native library and reads the message through Take.
        }
        catch (EntryPointNotFoundException) { }
#endif
    }

    /// <summary>Takes the failure the last bootstrap reported, if any.</summary>
    internal static string? Take()
    {
        var message = _message;
        _message = null;
        return message;
    }
}
