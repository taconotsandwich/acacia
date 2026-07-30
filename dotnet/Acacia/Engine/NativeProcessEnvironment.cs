using System.ComponentModel;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Environment writes that the native host reads back with <c>getenv</c> in the
/// same process. Public API consumed by source-generated bootstrap code in user
/// assemblies.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static partial class NativeProcessEnvironment
{
    /// <summary>Sets <paramref name="name"/>, or clears it when <paramref name="value"/> is null.</summary>
    public static void Set(string name, string? value)
    {
        Environment.SetEnvironmentVariable(name, value);

#if !ACACIA_BROWSER
        // On Unix the managed write only updates the CLR's own environment
        // cache, so a native getenv in this process still misses it. Windows
        // routes the managed write through SetEnvironmentVariableW, which
        // native readers already observe, and the browser has no process
        // environment at all.
        if (OperatingSystem.IsWindows() || OperatingSystem.IsBrowser())
            return;

        try
        {
            if (IsApple())
            {
                if (value is null)
                    AppleUnsetEnvironment(name);
                else
                    AppleSetEnvironment(name, value, 1);
                return;
            }

            if (value is null)
                UnixUnsetEnvironment(name);
            else
                UnixSetEnvironment(name, value, 1);
        }
        catch (DllNotFoundException)
        {
            // Callers report bootstrap failures from a catch block reached
            // through [UnmanagedCallersOnly]; an escaping exception there
            // aborts the process and loses the original error.
        }
        catch (EntryPointNotFoundException)
        {
        }
#endif
    }

#if !ACACIA_BROWSER
    private static bool IsApple() =>
        OperatingSystem.IsMacOS()
        || OperatingSystem.IsMacCatalyst()
        || OperatingSystem.IsIOS()
        || OperatingSystem.IsTvOS();

    [LibraryImport("libSystem", EntryPoint = "setenv", StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int AppleSetEnvironment(string name, string value, int overwrite);

    [LibraryImport("libSystem", EntryPoint = "unsetenv", StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int AppleUnsetEnvironment(string name);

    [LibraryImport("libc", EntryPoint = "setenv", StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int UnixSetEnvironment(string name, string value, int overwrite);

    [LibraryImport("libc", EntryPoint = "unsetenv", StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int UnixUnsetEnvironment(string name);
#endif
}
