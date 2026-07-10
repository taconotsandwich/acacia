using System.Runtime.InteropServices;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class NetworkAbiTests
{
    private static readonly string[] RemovedLegacyExports =
    [
        "acacia_net_listen",
        "acacia_net_connect",
        "acacia_net_quic_listen_with_identity",
        "acacia_net_quic_host_with_identity",
        "acacia_net_quic_connect_webpki",
        "acacia_net_quic_connect_custom_roots",
        "acacia_net_quic_connect_pinned_certificate",
        "acacia_net_standalone_create_quic_server",
        "acacia_net_authenticated_abi_v1",
        "acacia_net_quic_listen_authenticated_v1",
        "acacia_net_quic_host_authenticated_v1",
        "acacia_net_quic_connect_webpki_authenticated_v1",
        "acacia_net_quic_connect_custom_roots_authenticated_v1",
        "acacia_net_quic_connect_pinned_certificate_authenticated_v1",
        "acacia_net_standalone_create_quic_server_authenticated_v1",
    ];

    [Fact]
    public void AuthenticatedNetworkAbi_IsVersionedAndHasNoOldEntryPoints()
    {
        string path = Path.Combine(AppContext.BaseDirectory, NetworkLibraryFileName());
        Assert.True(File.Exists(path), $"Native network library was not staged at {path}.");
        IntPtr handle = NativeLibrary.Load(path);
        try
        {
            NativeLibraryResolver.ValidateAuthenticatedNetAbi(handle);
            foreach (string export in RemovedLegacyExports)
                Assert.False(NativeLibrary.TryGetExport(handle, export, out _), export);
        }
        finally
        {
            NativeLibrary.Free(handle);
        }
    }

    [Fact]
    public void AuthenticatedNetworkAbi_RejectsAnUnmarkedNativeLibrary()
    {
        IntPtr handle = NativeLibrary.Load(SystemLibraryName());
        try
        {
            Assert.Throws<BadImageFormatException>(() =>
                NativeLibraryResolver.ValidateAuthenticatedNetAbi(handle));
        }
        finally
        {
            NativeLibrary.Free(handle);
        }
    }

    [Fact]
    public void HttpAbi_IsVersionedAndRejectsUnmarkedLibraries()
    {
        string path = Path.Combine(AppContext.BaseDirectory, HttpLibraryFileName());
        Assert.True(File.Exists(path), $"Native HTTP library was not staged at {path}.");
        IntPtr handle = NativeLibrary.Load(path);
        try
        {
            NativeLibraryResolver.ValidateHttpAbi(handle);
            Assert.False(NativeLibrary.TryGetExport(handle, "acacia_http_abi_v1", out _));
        }
        finally
        {
            NativeLibrary.Free(handle);
        }

        handle = NativeLibrary.Load(SystemLibraryName());
        try
        {
            Assert.Throws<BadImageFormatException>(() => NativeLibraryResolver.ValidateHttpAbi(handle));
        }
        finally
        {
            NativeLibrary.Free(handle);
        }
    }

    private static string NetworkLibraryFileName()
    {
        if (OperatingSystem.IsWindows())
            return "acacia_net.dll";
        if (OperatingSystem.IsMacOS())
            return "libacacia_net.dylib";
        return "libacacia_net.so";
    }

    private static string HttpLibraryFileName()
    {
        if (OperatingSystem.IsWindows())
            return "acacia_http.dll";
        if (OperatingSystem.IsMacOS())
            return "libacacia_http.dylib";
        return "libacacia_http.so";
    }

    private static string SystemLibraryName()
    {
        if (OperatingSystem.IsWindows())
            return "kernel32.dll";
        if (OperatingSystem.IsMacOS())
            return "/usr/lib/libSystem.B.dylib";
        return "libc.so.6";
    }
}
