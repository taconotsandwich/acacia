using System.Reflection;
using Acacia.Editor.Windows;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed partial class EditorApiSurfaceTests
{
    [Fact]
    public void OnSelectionChanged_IsProtectedVirtualLikeOtherLifecycleCallbacks()
    {
        Assert.Null(typeof(EditorWindow).GetMethod("OnSelectionChanged", BindingFlags.Instance | BindingFlags.Public));
        var method = typeof(EditorWindow).GetMethod(
            "OnSelectionChanged",
            BindingFlags.Instance | BindingFlags.NonPublic
        );
        Assert.NotNull(method);
        Assert.True(method.IsFamily);
        Assert.True(method.IsVirtual);
    }

    [Theory]
    [InlineData("Acacia.Editor.Window.Windows.Unknown")]
    [InlineData(RouteIds.EDITOR_SESSION_APPLICATION_SUMMARY)]
    public void WindowHost_RefusesRoutesItDoesNotOwn(string api)
    {
        var host = new ManagedEditorWindowHost(() => { });
        var handled = host.TryDispatch(
            new EditorHostRequest(api, new Dictionary<string, object?>(), ExpectedResultType: null),
            out var response
        );
        Assert.False(handled);
        Assert.Null(response.Value);
        Assert.NotNull(response.Error);
        Assert.Equal(EditorHostErrorKind.MissingRoute, response.Error.Kind);
        Assert.Contains(api, response.Error.Message);
    }

    [Fact]
    public void WindowUpdates_RequirePositiveIntervalsAndDefaultTo100Milliseconds()
    {
        var window = new CallbackWindow();
        Assert.Equal(TimeSpan.FromMilliseconds(100), window.UpdateInterval);
        window.UpdateEvery(TimeSpan.FromMilliseconds(25));
        Assert.Throws<ArgumentOutOfRangeException>(() => window.UpdateEvery(TimeSpan.Zero));
        Assert.Throws<ArgumentOutOfRangeException>(() => window.UpdateEvery(TimeSpan.FromTicks(-1)));
        Assert.Equal(TimeSpan.FromMilliseconds(25), window.UpdateInterval);
    }

    [Fact]
    public void OpenWindows_ReceiveSelectionChangesFromEditorEvents()
    {
        var host = new NativeEditorHost(new RecordingTransport(), () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor("tests.callbacks", "Callbacks", "Tests", DockArea.Right),
                () => new CallbackWindow()
            );
            var window = EditorWindows.Open<CallbackWindow>();
            host.Events.Raise("""{"kind":"selectionChanged","previous":[],"current":["node"]}""");
            Assert.Equal(new[] { "selection" }, window.Calls);
            window.Close();
            host.Events.Raise("""{"kind":"selectionChanged","previous":["node"],"current":[]}""");
            Assert.Equal(new[] { "selection" }, window.Calls);
        }
    }

    [Fact]
    public void VisibilityAndFocus_ChangeOnceAndIgnoreAnotherWindowsStaleClear()
    {
        var host = new NativeEditorHost(new RecordingTransport(), () => { });
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor("tests.callbacks", "Callbacks", "Tests", DockArea.Right),
                () => new CallbackWindow()
            );
            var window = EditorWindows.Open<CallbackWindow>();
            host.Windows.SetVisibility(new[] { "tests.callbacks" });
            host.Windows.SetVisibility(new[] { "tests.callbacks" });
            host.Windows.SetFocus(null, "tests.callbacks");
            host.Windows.SetFocus(null, "tests.callbacks");
            host.Windows.SetFocus("another-window", null);
            Assert.Equal(new[] { "visible", "focus" }, window.Calls);
            host.Windows.SetVisibility(Array.Empty<string>());
            host.Windows.SetVisibility(Array.Empty<string>());
            Assert.Equal(new[] { "visible", "focus", "lost", "invisible" }, window.Calls);
        }
    }

    private sealed class CallbackWindow : EditorWindow
    {
        public void UpdateEvery(TimeSpan interval) => UpdateInterval = interval;

        internal readonly List<string> Calls = new();

        protected override void OnSelectionChanged() => Calls.Add("selection");

        protected override void OnFocus() => Calls.Add("focus");

        protected override void OnLostFocus() => Calls.Add("lost");

        protected override void OnBecameVisible() => Calls.Add("visible");

        protected override void OnBecameInvisible() => Calls.Add("invisible");
    }
}
