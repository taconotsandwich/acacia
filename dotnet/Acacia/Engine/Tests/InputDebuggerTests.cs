using Xunit;

namespace Acacia.Engine.Tests;

[ExecutionOrder(-5)]
internal sealed partial class InputDebuggerEarlyScript : AcaciaScript
{
    internal Action Visit { get; init; } = static () => { };
    internal void Handle() => Visit();
}

[ExecutionOrder(5)]
internal sealed partial class InputDebuggerLateScript : AcaciaScript
{
    internal Action Visit { get; init; } = static () => { };
    internal void Handle() => Visit();
}

public sealed class InputDebuggerTests
{
    [Fact]
    public void debugger_lists_handlers_by_execution_order_with_their_owner()
    {
        InputSession.End();
        var calls = new List<string>();
        var early = new InputDebuggerEarlyScript { Visit = () => calls.Add("early") };
        var late = new InputDebuggerLateScript { Visit = () => calls.Add("late") };
        early.TryActivateLifecycle();
        late.TryActivateLifecycle();
        Action first = () => calls.Add("first");
        Action second = () => calls.Add("second");
        InputHandlerTable table = InputSession.Current.Handlers;
        try
        {
            table.Add(2, 17, InputHandlerEvent.Started, new Handler(late.Handle));
            table.Add(2, 17, InputHandlerEvent.Started, new Handler(first));
            table.Add(2, 17, InputHandlerEvent.Started, new Handler(second));
            table.Add(2, 17, InputHandlerEvent.Started, new Handler(early.Handle));
            table.Add(2, 17, InputHandlerEvent.Performed, new Handler(late.Handle));
            var snapshot = Input.GetHandlers();
            var started = snapshot.Where(row => row.Event == "Started").ToArray();
            Assert.Equal(new[] { -5, 0, 0, 5 }, started.Select(row => row.ExecutionOrder));
            Assert.Equal(new[] { typeof(InputDebuggerEarlyScript).FullName!, "Session", "Session", typeof(InputDebuggerLateScript).FullName! }, started.Select(row => row.Owner));
            Assert.All(started, row => { Assert.Equal(2, row.UserIndex); Assert.Equal(17UL, row.ActionId); Assert.True(row.Enabled); });
            Assert.EndsWith(first.Method.Name, started[1].Method);
            Assert.EndsWith(second.Method.Name, started[2].Method);
            var invoker = new Invoker();
            table.Dispatch(2, 17, InputHandlerEvent.Started, ref invoker);
            Assert.Equal(new[] { "early", "first", "second", "late" }, calls);
            table.Remove(2, 17, InputHandlerEvent.Started, first);
            Assert.Equal(4, Input.GetHandlers().Count);
            Assert.Equal(5, snapshot.Count);
            late.TryDeactivateLifecycle();
            Assert.All(Input.GetHandlers().Where(row => row.Owner == typeof(InputDebuggerLateScript).FullName), row => Assert.False(row.Enabled));
        }
        finally
        {
            InputSession.End();
        }
        Assert.Empty(Input.GetHandlers());
    }

    [Fact]
    public unsafe void DiagnosticBridgeCopiesTheCapturedSnapshotOnce()
    {
        InputSession.End();
        try
        {
            InputSession.Current.Handlers.Add(3, 19, InputHandlerEvent.Canceled, new Handler(static () => { }));
            int length = PlayModeRuntime.InvokeReadInputHandlers(0, 0);
            Assert.True(length > 0);
            InputSession.End();
            var bytes = new byte[length];
            fixed (byte* destination = bytes)
            {
                Assert.Equal(length, PlayModeRuntime.InvokeReadInputHandlers((nint)destination, length - 1));
                Assert.Equal(length, PlayModeRuntime.InvokeReadInputHandlers((nint)destination, length));
                Assert.Equal(-1, PlayModeRuntime.InvokeReadInputHandlers((nint)destination, length));
            }
            using var document = System.Text.Json.JsonDocument.Parse(bytes);
            var entry = Assert.Single(document.RootElement.EnumerateArray());
            Assert.Equal(3, entry.GetProperty("user_index").GetInt32());
            Assert.Equal(19UL, entry.GetProperty("action_id").GetUInt64());
            Assert.Equal("Canceled", entry.GetProperty("event").GetString());
            Assert.Equal("Session", entry.GetProperty("owner").GetString());
            Assert.True(entry.GetProperty("enabled").GetBoolean());
            Assert.Equal(-1, PlayModeRuntime.InvokeReadInputHandlers(0, 1));
            Assert.Equal(-1, PlayModeRuntime.InvokeReadInputHandlers(0, -1));
        }
        finally
        {
            InputSession.End();
        }
    }

    private sealed class Handler(Action callback) : InputHandler(callback)
    {
        internal override Delegate Delegate => callback;
    }

    private struct Invoker : IInputHandlerInvoker
    {
        public void Invoke(InputHandler handler) => ((Action)handler.Delegate)();
    }
}
