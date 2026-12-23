using System.Globalization;
using System.Runtime.CompilerServices;
using Acacia.Editor.Authoring;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Editor.Tests;

/// <summary>
/// Extension code that fails reaches the editor Console, through the report
/// sink, with what owns it and its stack trace.
/// </summary>
[Collection(EditorReportsCollection.Name)]
public sealed class EditorReportTests
{
    [Fact]
    public void A_failing_action_handler_is_reported_with_its_window_and_the_batch_still_runs()
    {
        const ulong canvas = (1UL << 32) | 7UL;
        var host = new NativeEditorHost(new NullTransport());
        using var reports = new EditorReportCapture();
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor(FailingWindow.Id, "Failing Window", "Tests", DockArea.Right),
                () => new FailingWindow()
            );
            var window = EditorWindows.Open<FailingWindow>();

            host.Windows.Present(
                new Dictionary<string, ulong> { [FailingWindow.Id] = canvas },
                new Dictionary<string, WireUIEvent[]>
                {
                    [canvas.ToString(CultureInfo.InvariantCulture)] =
                    [
                        Click(canvas, "apply", sequence: 1),
                        new WireUIEvent(1, 2, []),
                        Click(canvas, "next", sequence: 3),
                    ],
                }
            );

            Assert.Equal(new[] { "after:apply", "next" }, window.Handled);
            EditorWindowRegistry.Close(FailingWindow.Id);
        }

        string owner =
            $"Acacia editor window '{FailingWindow.Id}' ({typeof(FailingWindow).FullName} in extension "
            + $"'{typeof(FailingWindow).Assembly.GetName().Name}')";
        Assert.Collection(
            reports.Errors,
            handler =>
            {
                Assert.StartsWith($"{owner} failed to handle the 'click' event of 'apply': ", handler);
                Assert.Contains("the apply handler cannot run", handler);
                Assert.Contains(nameof(ThrowFromExtension), handler);
            },
            unread => Assert.StartsWith($"{owner} could not read UI event 2 of frame 1: ", unread)
        );
    }

    [Fact]
    public void Tool_lifecycle_failures_are_reported_with_their_stack()
    {
        using var reports = new EditorReportCapture();
        var tools = new EditorToolHost();
        tools.Enable([
            new EditorToolEntry(Tool(FailingTool.Unready), () => new FailingTool(failsToEnable: true)),
            new EditorToolEntry(Tool(FailingTool.Stuck), () => new FailingTool(failsToEnable: false)),
        ]);
        Assert.True(tools.Activate(FailingTool.Stuck));
        tools.Disable();

        Assert.Collection(
            reports.Errors,
            enable =>
                AssertReported(
                    enable,
                    $"Acacia editor tool '{FailingTool.Unready}' failed to enable: ",
                    "the tool cannot enable"
                ),
            deactivate =>
                AssertReported(
                    deactivate,
                    "Acacia editor tool failed while it was deactivated: ",
                    "the tool cannot deactivate"
                ),
            disable =>
                AssertReported(
                    disable,
                    $"Acacia editor tool '{FailingTool.Stuck}' failed to disable: ",
                    "the tool cannot disable"
                )
        );
    }

    [Fact]
    public void Overlay_and_settings_page_failures_at_unload_are_reported_with_their_stack()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(FailingSettingsPage).Assembly.Location,
        ]);
        using var reports = new EditorReportCapture();
        session.Invoke(() =>
        {
            session.Overlays.Register(
                new EditorOverlayDescriptor(FailingOverlay.Id, "Failing Overlay", DefaultDisplay: true),
                () => new FailingOverlay()
            );
            session.Overlays.OpenViewport("main");
            session.SettingsPages.Show(FailingSettingsPage.Path);
        });
        session.Dispose();

        Assert.Collection(
            reports.Errors,
            overlay =>
            {
                Assert.StartsWith("Acacia editor overlay shutdown failed: ", overlay);
                Assert.Contains($"Overlay '{FailingOverlay.Id}' failed while destroyed in viewport 'main': ", overlay);
                Assert.Contains(nameof(ThrowFromExtension), overlay);
            },
            page =>
            {
                Assert.StartsWith("Acacia editor settings page shutdown failed: ", page);
                Assert.Contains(FailingSettingsPage.Failure, page);
                Assert.Contains($"{nameof(FailingSettingsPage)}.OnDeactivate", page);
            }
        );
    }

    [Fact]
    public void A_failing_command_is_reported_with_its_stack_and_fails_with_its_message()
    {
        const string id = "acacia.tests.failing-command";
        var host = new NativeEditorHost(new NullTransport());
        using var reports = new EditorReportCapture();
        using (EditorApi.InstallBridge(new EditorHostBridge(host)))
        {
            EditorCommands.Register(new CommandDescriptor(id, "Failing Command", "Tests", ""), _ =>
                ThrowFromExtension("the command cannot run")
            );
            var failure = Assert.Throws<InvalidOperationException>(() => EditorCommands.Execute(id));
            Assert.Equal($"command '{id}' failed: the command cannot run", failure.Message);
        }

        AssertReported(
            Assert.Single(reports.Errors),
            $"Acacia editor command '{id}' failed: System.InvalidOperationException: ",
            "the command cannot run"
        );
    }

    private static void AssertReported(string report, string prefix, string failure)
    {
        Assert.StartsWith(prefix, report);
        Assert.Contains(failure, report);
        Assert.Contains(nameof(ThrowFromExtension), report);
    }

    private static EditorToolDescriptor Tool(string id) => new(id, id, EditorTargetDimensions.All, "wrench", 0);

    // Extension code that throws: its frame names it in the stack trace a report keeps.
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void ThrowFromExtension(string message) => throw new InvalidOperationException(message);

    private static WireUIEvent Click(ulong canvas, string authoredId, ulong sequence)
    {
        var target = Element.FromWire(canvas);
        var init = new UIEventInit(
            EventType: "click",
            Target: target,
            CurrentTarget: target,
            DispatchPhase: UIDispatchPhase.Target,
            Bubbles: true,
            Cancelable: true,
            Composed: true,
            IsTrusted: true,
            Frame: 1,
            Sequence: sequence,
            Window: 0,
            Modifiers: UIActionModifiers.None,
            AuthoredId: authoredId,
            CollectionView: null,
            CollectionKey: null,
            Subject: 0
        );
        return new WireUIEvent(1, sequence, UIEventCodec.Write(new UIEvent(in init)));
    }

    private sealed class NullTransport : IEditorHostTransport
    {
        public string Dispatch(string requestJson) => """{"value":null,"error":null,"message":"","refreshHints":[]}""";
    }

    private sealed class FailingTool(bool failsToEnable) : EditorTool
    {
        public const string Unready = "acacia.tests.unready-tool";
        public const string Stuck = "acacia.tests.stuck-tool";

        protected override void OnEnable()
        {
            if (failsToEnable)
                ThrowFromExtension("the tool cannot enable");
        }

        protected override void OnWillBeDeactivated() => ThrowFromExtension("the tool cannot deactivate");

        protected override void OnDisable() => ThrowFromExtension("the tool cannot disable");
    }

    private sealed class FailingOverlay : EditorOverlay
    {
        public const string Id = "acacia.tests.failing-overlay";

        protected override void OnWillBeDestroyed() => ThrowFromExtension("the overlay cannot be destroyed");
    }

    private sealed class FailingWindow : EditorWindow
    {
        public const string Id = "acacia.tests.failing-window";

        public List<string> Handled { get; } = new();

        protected override void CreateGui(EditorGui gui)
        {
            gui.Load("Editor/Failing.html");
            gui.OnAction("apply", _ => ThrowFromExtension("the apply handler cannot run"));
            gui.OnAction("apply", action => Handled.Add("after:" + action.AuthoredId));
            gui.OnAction("next", action => Handled.Add(action.AuthoredId));
        }
    }
}
