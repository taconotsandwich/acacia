using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Windows;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class EditorPluginLiveHostTests
{
    [ThreadStatic] private static byte[]? response;
    [ThreadStatic] private static List<string>? requests;

    [Fact]
    public unsafe void A_registered_command_uses_the_live_transport_once_and_unbinds_cleanly()
    {
        delegate* unmanaged<nint, void> bind = &EditorPluginBootstrap.BindStartupHost;
        delegate* unmanaged[Cdecl]<nint, int, nint, int, int> dispatch = &Dispatch;
        requests = new List<string>();
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        bind((nint)dispatch);
        try
        {
            session.Invoke(() =>
            {
                EditorCommands.Register(new CommandDescriptor("test.live", "Live", "Tests", ""),
                    _ => EditorConsole.Clear());
                EditorCommands.Execute("test.live");
            });
            Assert.Equal(new[] { EditorRoutes.DIAGNOSTICS_EDITOR_CONSOLE_CLEAR }, requests);
            bind(0);
            session.Invoke(() => Assert.Throws<EditorBridgeUnavailableException>(EditorConsole.Clear));
            Assert.Single(requests);
        }
        finally
        {
            bind(0);
            requests = null;
            response = null;
        }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    private static int Dispatch(nint input, int length, nint output, int capacity)
    {
        if (input != 0)
        {
            byte[] bytes = new byte[length];
            Marshal.Copy(input, bytes, 0, length);
            using var request = JsonDocument.Parse(bytes);
            requests!.Add(request.RootElement.GetProperty("api").GetString()!);
            response = Encoding.UTF8.GetBytes("""
                {"value":null,"error":null,"message":"","refreshHints":[]}
                """);
        }
        if (response is null) return -1;
        if (capacity >= response.Length) Marshal.Copy(response, 0, output, response.Length);
        return response.Length;
    }
}
