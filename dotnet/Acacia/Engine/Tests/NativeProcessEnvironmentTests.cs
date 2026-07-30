using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The managed bootstrap reports its failure detail to the native host through
/// process environment variables that Rust reads with <c>std::env::var</c>
/// (crates/acacia-script-cs/src/hosting/nativeaot.rs,
/// crates/acacia-runtime/src/managed_scripts/coreclr.rs and play.rs). A managed
/// <c>Environment.SetEnvironmentVariable</c> only mutates the CLR's own cache on
/// Unix, so the write is pinned here against a native <c>getenv</c> in this
/// process.
/// </summary>
public partial class NativeProcessEnvironmentTests
{
    private const string ProbeName = "ACACIA_NATIVE_ENV_PROBE";

    [Fact]
    public void Set_IsVisibleToNativeGetenv_AndClears()
    {
        if (OperatingSystem.IsWindows() || OperatingSystem.IsBrowser())
            return;

        const string value = "managed bootstrap detail";
        try
        {
            NativeProcessEnvironment.Set(ProbeName, value);

            Assert.Equal(value, Environment.GetEnvironmentVariable(ProbeName));
            Assert.Equal(value, NativeRead(ProbeName));

            NativeProcessEnvironment.Set(ProbeName, null);

            Assert.Null(Environment.GetEnvironmentVariable(ProbeName));
            Assert.Null(NativeRead(ProbeName));
        }
        finally
        {
            NativeProcessEnvironment.Set(ProbeName, null);
        }
    }

    private static string? NativeRead(string name)
    {
        IntPtr value = IsApple() ? AppleGetEnvironment(name) : UnixGetEnvironment(name);
        return value == IntPtr.Zero ? null : Marshal.PtrToStringUTF8(value);
    }

    private static bool IsApple() =>
        OperatingSystem.IsMacOS()
        || OperatingSystem.IsMacCatalyst()
        || OperatingSystem.IsIOS()
        || OperatingSystem.IsTvOS();

    [LibraryImport("libSystem", EntryPoint = "getenv", StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial IntPtr AppleGetEnvironment(string name);

    [LibraryImport("libc", EntryPoint = "getenv", StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial IntPtr UnixGetEnvironment(string name);
}
