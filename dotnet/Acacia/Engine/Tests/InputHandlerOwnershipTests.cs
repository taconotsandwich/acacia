using System.Text;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

/// Handlers owned by scripts, driven through the script bridge's lifecycle
/// entry points and the test world's injected Jump frames.
public sealed class InputHandlerOwnershipTests
{
    private static readonly ulong JumpId = XxHash64.Hash(Encoding.UTF8.GetBytes("Gameplay/Jump"));

    private const int SilentHandlers = 16;

    internal static InputAction<bool> Jump() =>
        new(Input.Input.PrimaryUser, JumpId, "Gameplay/Jump", InputTypes.Button);

    [Fact]
    public void HandlerOnADisabledScriptIsSkipped()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        var log = new List<string>();
        var script = new InputOwnershipListenerScript { Label = "listener", Log = log };

        RunWithScripts(
            (world, scripts) =>
            {
                ulong handle = scripts.Add(script);
                scripts.Enable(handle);
                Jump().Started += script.OnJump;

                Press(world);
                scripts.Disable(handle);
                Press(world);
                scripts.Enable(handle);
                Press(world);
            }
        );

        Assert.Equal(new[] { "listener", "listener" }, log);
    }

    [Fact]
    public void HandlerOnADestroyedScriptIsRemovedWithOneWarning()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        var log = new List<string>();
        var warnings = new List<string>();
        var script = new InputOwnershipListenerScript { Label = "listener", Log = log };
        Action<string> previousSink = InputHandlerTable.WarningSink;
        InputHandlerTable.WarningSink = warnings.Add;
        try
        {
            RunWithScripts(
                (world, scripts) =>
                {
                    ulong handle = scripts.Add(script);
                    scripts.Enable(handle);
                    InputAction<bool> jump = Jump();
                    jump.Started += script.OnJump;
                    jump.Performed += script.OnJump;
                    scripts.Destroy(handle);

                    Press(world);
                    world.InjectButton(Input.Input.PrimaryUser.Index, JumpId, ActionPhase.Performed);
                    InputCallbackDispatcher.DrainAndDispatch();
                    Press(world);

                    // Both of its handlers left the table, so no user is drained.
                    Assert.Empty(InputSession.Current.Handlers.ActionUsers);
                }
            );
        }
        finally
        {
            InputHandlerTable.WarningSink = previousSink;
        }

        Assert.Empty(log);
        string warning = Assert.Single(warnings);
        Assert.Contains(typeof(InputOwnershipListenerScript).FullName!, warning);
    }

    [Fact]
    public void HandlersRunByExecutionOrderThenSubscriptionOrder()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        var log = new List<string>();
        var late = new InputOwnershipLateScript { Log = log };
        var first = new InputOwnershipListenerScript { Label = "first", Log = log };
        var second = new InputOwnershipListenerScript { Label = "second", Log = log };
        var early = new InputOwnershipEarlyScript { Log = log };

        RunWithScripts(
            (world, scripts) =>
            {
                foreach (AcaciaScript script in new AcaciaScript[] { late, first, second, early })
                    scripts.Enable(scripts.Add(script));
                InputAction<bool> jump = Jump();
                jump.Started += late.OnJump;
                jump.Started += first.OnJump;
                // Subscribed outside any script, so the session owns it at order 0.
                jump.Started += (in InputActionContext<bool> context) => log.Add("session");
                jump.Started += second.OnJump;
                jump.Started += early.OnJump;

                Press(world);
            }
        );

        Assert.Equal(new[] { "early", "first", "session", "second", "late" }, log);
    }

    [Fact]
    public void LambdaCapturingLocalsIsOwnedByTheSubscribingScript()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        var script = new InputOwnershipAwakeScript();
        int whileEnabled = -1;

        RunWithScripts(
            (world, scripts) =>
            {
                ulong handle = scripts.Add(script);
                scripts.Awake(handle);
                scripts.Enable(handle);
                Press(world);
                whileEnabled = script.Starts;

                scripts.Disable(handle);
                Press(world);
            }
        );

        Assert.Equal(1, whileEnabled);
        Assert.Equal(1, script.Starts);
    }

    [Fact]
    public void DispatchAllocatesTheSameAfterTheSharedPoolLosesItsArrays()
    {
        var table = new InputHandlerTable();
        for (int index = 0; index < SilentHandlers; index++)
            table.Add(user: 0, JumpId, InputHandlerEvent.Started, new SilentHandler());
        for (int frame = 0; frame < 8; frame++)
            MeasureDispatchAllocation(table);
        long steady = MeasureDispatchAllocation(table);

        ScriptDispatchPacketTests.EmptySharedPool<InputHandler>();

        Assert.Equal(steady, MeasureDispatchAllocation(table));
    }

    private static long MeasureDispatchAllocation(InputHandlerTable table)
    {
        var invoker = new CountingInvoker();
        long before = GC.GetAllocatedBytesForCurrentThread();
        table.Dispatch(user: 0, JumpId, InputHandlerEvent.Started, ref invoker);
        long allocated = GC.GetAllocatedBytesForCurrentThread() - before;
        Assert.Equal(SilentHandlers, invoker.Invoked);
        return allocated;
    }

    private sealed class SilentHandler() : InputHandler(Silent)
    {
        private static readonly Action Silent = static () => { };

        internal override Delegate Delegate => Silent;
    }

    private struct CountingInvoker : IInputHandlerInvoker
    {
        internal int Invoked;

        public void Invoke(InputHandler handler) => Invoked++;
    }

    private static void Press(NativeInputWorld world)
    {
        world.InjectButton(Input.Input.PrimaryUser.Index, JumpId, ActionPhase.Started);
        InputCallbackDispatcher.DrainAndDispatch();
    }

    private static void RunWithScripts(Action<NativeInputWorld, LiveScripts> body)
    {
        using NativeInputWorld world = NativeInputWorld.Install();
        using var scripts = new LiveScripts();
        try
        {
            body(world, scripts);
        }
        finally
        {
            InputSession.End();
        }
    }

    /// Scripts held by GC handles and given lifecycle calls as the native
    /// dispatch would; disposing destroys the ones still alive.
    internal sealed class LiveScripts : IDisposable
    {
        private readonly Dictionary<ulong, ulong> _entityBits = new();
        private ulong _nextEntityBits = 0x0000_0001_0000_7001;

        internal ulong Add(AcaciaScript script)
        {
            ulong handle = MarshalHelper.Alloc(script);
            PlayModeRuntime.TrackGCHandle(handle);
            _entityBits[handle] = _nextEntityBits++;
            return handle;
        }

        internal void Awake(ulong handle) => ScriptBridge.InvokeAwake(handle, _entityBits[handle]);

        internal void Enable(ulong handle) => ScriptBridge.InvokeEnable(handle, _entityBits[handle]);

        internal void Disable(ulong handle) => ScriptBridge.InvokeDisable(handle, _entityBits[handle]);

        internal void Destroy(ulong handle)
        {
            ScriptBridge.InvokeDestroy(handle, _entityBits[handle]);
            _entityBits.Remove(handle);
        }

        public void Dispose()
        {
            foreach (ulong handle in _entityBits.Keys.ToArray())
                Destroy(handle);
        }
    }
}
