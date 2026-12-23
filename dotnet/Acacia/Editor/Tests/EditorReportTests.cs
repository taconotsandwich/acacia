using System.Globalization;
using System.Runtime.CompilerServices;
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
