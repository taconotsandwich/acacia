using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class EditorPluginLiveHostTests
{
    [ThreadStatic] private static byte[]? response;
    [ThreadStatic] private static List<string>? requests;

    [Fact]
    public unsafe void A_registered_command_uses_the_live_transport_once_and_unbinds_cleanly()
    {
        delegate* unmanaged<delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int>, void> bind =
            &EditorPluginBootstrap.BindStartupHost;
        delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> dispatch = &Dispatch;
        requests = new List<string>();
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        bind(dispatch);
        try
        {
            session.Invoke(() =>
            {
                EditorCommands.Register(new CommandDescriptor("test.live", "Live", "Tests", ""),
                    _ => EditorConsole.Clear());
                EditorCommands.Execute("test.live");
            });
            Assert.Equal(new[] { EditorRoutes.DIAGNOSTICS_EDITOR_CONSOLE_CLEAR }, requests);
            bind(null);
            session.Invoke(() => Assert.Throws<EditorBridgeUnavailableException>(EditorConsole.Clear));
            Assert.Single(requests);
        }
        finally
        {
            bind(null);
            requests = null;
            response = null;
        }
    }

    [Acacia.Editor.Agentic.AgenticTool("tests.live.clear")]
    internal static async Task ClearFromTool() { await Task.Yield(); EditorConsole.Clear(); }

    [Fact]
    public unsafe void Agentic_tool_calls_the_current_live_host_and_reports_unbinding()
    {
        delegate* unmanaged<delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int>, void> bind =
            &EditorPluginBootstrap.BindStartupHost;
        delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> dispatch = &Dispatch;
        requests = new List<string>();
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([typeof(EditorPluginLiveHostTests).Assembly.Location]);
        bind(dispatch);
        try
        {
            JsonElement Run() => AgenticToolTests.Wait(session, "live", AgenticToolTests.Call(session, "agenticStart", "live", "tests.live.clear"));
            var result = Run();
            Assert.True(result.TryGetProperty("value", out _));
            Assert.Equal(new[] { EditorRoutes.DIAGNOSTICS_EDITOR_CONSOLE_CLEAR }, requests);
            bind(null);
            result = Run();
            Assert.Equal("tool_failed", result.GetProperty("error").GetProperty("code").GetString());
            Assert.Single(requests);
        }
        finally { bind(null); requests = null; response = null; }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    private static unsafe int Dispatch(byte* input, int length, byte* output, int capacity)
    {
        if (input != null)
        {
            byte[] bytes = new ReadOnlySpan<byte>(input, length).ToArray();
            using var request = JsonDocument.Parse(bytes);
            requests!.Add(request.RootElement.GetProperty("api").GetString()!);
            response = Encoding.UTF8.GetBytes("""
                {"value":null,"error":null,"message":"","refreshHints":[]}
                """);
        }
        if (response is null) return -1;
        if (capacity >= response.Length) response.CopyTo(new Span<byte>(output, capacity));
        return response.Length;
    }

    [Fact]
    public void Reload_RestoresSerializedWindowFieldsBeforeOnEnable()
    {
        var paths = new[] { typeof(RestoredWindow).Assembly.Location };
        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(paths);
        EditorPluginBootstrap.EditorPluginStartupSession? next = null;
        try
        {
            first.Invoke(() => first.Windows.OpenById(RestoredWindow.Id));
            var before = first.Windows.OpenWindow(RestoredWindow.Id)!;
            SetField(before, nameof(RestoredWindow.Count), 7);
            SetField(before, "label", "kept");
            SetField(before, nameof(RestoredWindow.Transient), 3);

            next = EditorPluginBootstrap.ReloadForTesting(first, paths);

            var after = next.Windows.OpenWindow(RestoredWindow.Id)!;
            Assert.NotSame(before.GetType(), after.GetType());
            Assert.Equal(
                "7|kept|0",
                after.GetType().GetField(nameof(RestoredWindow.SeenOnEnable))!.GetValue(after));
        }
        finally
        {
            next?.Dispose();
            first.Dispose();
        }
    }

    private static void SetField(object target, string name, object value) =>
        target.GetType()
            .GetField(name, BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic)!
            .SetValue(target, value);

    // Kept across a reload: the public and [SerializeField] fields. Not kept:
    // the [NonSerialized] ones, which start fresh in the new instance.
    public sealed class RestoredWindow : EditorWindow
    {
        public const string Id = "acacia.tests.reload.window";

        public int Count;
        [SerializeField] private string label = "default";
        [NonSerialized] public int Transient;
        [NonSerialized] public string SeenOnEnable = "";

        public override void OnEnable() => SeenOnEnable = $"{Count}|{label}|{Transient}";

        [OnCodeInitializing]
        private static void Register() =>
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor(Id, "Restored", "Tests", DockArea.Right),
                () => new RestoredWindow());
    }
}
