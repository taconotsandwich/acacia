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

    [Fact]
    public void Reload_RestoresSerializedWindowFieldsBeforeOnEnable()
    {
        var paths = new[] { typeof(RestoredWindow).Assembly.Location };
        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(paths);
        EditorPluginBootstrap.EditorPluginStartupSession? next = null;
        try
        {
            first.Invoke(() => EditorWindowRegistry.Open(RestoredWindow.Id));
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
