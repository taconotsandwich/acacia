using System.IO.Hashing;
using System.Text;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class ScriptHarnessTests
{
    private const ushort AwakeBit = 1 << 0;
    private const ushort StartBit = 1 << 1;
    private const ushort UpdateBit = 1 << 2;
    private const ushort FixedUpdateBit = 1 << 3;
    private const ushort LateUpdateBit = 1 << 4;
    private const ushort OnEnableBit = 1 << 5;
    private const ushort EveryLifecycleCallback = 0x3FFF;
    private const ulong LayoutFingerprint = 0x5C21_7A0E_4A11_0001UL;
    private const ulong ManagedScriptStateDomain = 0x4143_4143_4941_4D53UL;
    private const byte DeclaredAccess = 1;

    private static bool HarnessIsAvailable() =>
        NativeFfiFixture.IsAvailable(
            "script harness",
            "acacia_script_harness_install",
            "acacia_script_harness_uninstall",
            "acacia_script_harness_set_delta_time",
            "acacia_script_harness_set_unscaled_delta_time",
            "acacia_script_harness_set_fixed_delta_time",
            "acacia_script_harness_update",
            "acacia_script_harness_fixed_update",
            "acacia_script_harness_late_update",
            "acacia_script_harness_application_signal",
            "acacia_script_harness_destroy",
            "acacia_script_register_type",
            "acacia_script_set_lifecycle_descriptor",
            "acacia_script_attach",
            "acacia_node_create_with_dimension"
        );

    [Fact]
    public void Attach_Runs_Awake_Then_OnEnable()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        RegisterLifecycleScript(declaredBits: 0);
        var log = new List<string>();

        harness.Attach(harness.Spawn(), new ScriptHarnessLifecycleScript { Log = log });

        Assert.Equal(["Awake", "OnEnable"], log);
    }

    [Fact]
    public void Update_Starts_Every_Script_Before_Any_Update_And_Starts_Each_Once()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        RegisterLifecycleScript(declaredBits: 0);
        var log = new List<string>();
        harness.Attach(harness.Spawn(), new ScriptHarnessLifecycleScript { Log = log, Label = "a" });
        harness.Attach(harness.Spawn(), new ScriptHarnessLifecycleScript { Log = log, Label = "b" });
        log.Clear();

        harness.Update();
        Assert.Equal(["a.Start", "b.Start"], log.Take(2).Order());
        Assert.Equal(["a.Update", "b.Update"], log.Skip(2).Order());
        log.Clear();

        harness.Update();
        Assert.Equal(["a.Update", "b.Update"], log.Order());
    }

    [Fact]
    public void FixedUpdate_And_LateUpdate_Run_Only_On_Started_Scripts()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        RegisterLifecycleScript(declaredBits: 0);
        var log = new List<string>();
        harness.Attach(harness.Spawn(), new ScriptHarnessLifecycleScript { Log = log });
        log.Clear();

        harness.FixedUpdate();
        harness.LateUpdate();
        Assert.Empty(log);

        harness.Update();
        harness.FixedUpdate();
        harness.LateUpdate();
        Assert.Equal(["Start", "Update", "FixedUpdate", "LateUpdate"], log);
    }

    [Fact]
    public void Declared_Callbacks_Run_In_Order_Like_Exclusive_Ones()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        RegisterLifecycleScript(declaredBits: StartBit | UpdateBit | FixedUpdateBit | LateUpdateBit);
        var log = new List<string>();
        harness.Attach(harness.Spawn(), new ScriptHarnessLifecycleScript { Log = log });
        log.Clear();

        harness.Update();
        harness.FixedUpdate();
        harness.LateUpdate();

        Assert.Equal(["Start", "Update", "FixedUpdate", "LateUpdate"], log);
    }

    [Fact]
    public void Application_Signals_Reach_Started_Scripts()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        RegisterLifecycleScript(declaredBits: 0);
        var log = new List<string>();
        harness.Attach(harness.Spawn(), new ScriptHarnessLifecycleScript { Log = log });
        harness.Update();
        log.Clear();

        harness.OnApplicationFocusLost();
        harness.OnApplicationFocusGained();
        harness.OnApplicationSuspended();
        harness.OnApplicationResumed();
        harness.OnLowMemory();
        harness.OnApplicationQuit();

        Assert.Equal(
            [
                "OnApplicationFocusLost",
                "OnApplicationFocusGained",
                "OnApplicationSuspended",
                "OnApplicationResumed",
                "OnLowMemory",
                "OnApplicationQuit",
            ],
            log
        );
    }

    [Fact]
    public void The_Clock_Moves_By_The_Deltas_The_Test_Sets()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        RegisterLifecycleScript(declaredBits: 0);
        var script = new ScriptHarnessLifecycleScript();
        harness.Attach(harness.Spawn(), script);
        Assert.Equal(0ul, Time.FrameCount);
        double elapsed = Time.ElapsedTime;
        double unscaledElapsed = Time.UnscaledElapsedTime;
        ulong fixedTicks = Time.FixedTickCount;
        double fixedElapsed = Time.FixedElapsedTime;

        harness.SetDeltaTime(0.5f);
        harness.SetUnscaledDeltaTime(0.25f);
        harness.SetFixedDeltaTime(0.125f);
        harness.Update();
        harness.Update();
        harness.FixedUpdate();

        Assert.Equal(0.5f, script.UpdateDeltaTime);
        Assert.Equal(0.125f, script.FixedUpdateDeltaTime);
        Assert.Equal(2ul, Time.FrameCount);
        Assert.Equal(elapsed + 1.0, Time.ElapsedTime);
        Assert.Equal(unscaledElapsed + 0.5, Time.UnscaledElapsedTime);
        Assert.Equal(fixedTicks + 1, Time.FixedTickCount);
        Assert.Equal(fixedElapsed + 0.125, Time.FixedElapsedTime);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Awake_And_OnEnable_Read_And_Set_The_Clock_As_The_Test_Does(bool declared)
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        const ushort callbacks = AwakeBit | OnEnableBit;
        Register<ScriptHarnessClockScript>(callbacks, declaredBits: declared ? callbacks : (ushort)0);
        harness.SetDeltaTime(0.5f);
        harness.SetUnscaledDeltaTime(0.25f);
        harness.Update();
        harness.Update();
        ulong frames = Time.FrameCount;
        double elapsed = Time.ElapsedTime;
        float unscaledDelta = Time.UnscaledDeltaTime;
        Assert.Equal(2ul, frames);
        Assert.Equal(1.0, elapsed);
        Assert.Equal(0.25f, unscaledDelta);
        Assert.Equal(1f, Time.TimeScale);
        var script = new ScriptHarnessClockScript();

        harness.Attach(harness.Spawn(), script);

        Assert.Equal(frames, script.AwakeFrameCount);
        Assert.Equal(elapsed, script.AwakeElapsedTime);
        Assert.Equal(unscaledDelta, script.AwakeUnscaledDeltaTime);
        Assert.Equal(frames, script.OnEnableFrameCount);
        Assert.Equal(elapsed, script.OnEnableElapsedTime);
        Assert.Equal(1f, script.OnEnableScaleBeforeSet);
        Assert.Equal(ScriptHarnessClockScript.ScaleSetInOnEnable, script.OnEnableScaleAfterSet);
        Assert.Equal(ScriptHarnessClockScript.ScaleSetInOnEnable, Time.TimeScale);
    }

    [Fact]
    public void Time_Steps_Must_Be_Finite_And_Not_Negative_And_The_Fixed_One_Positive()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();

        foreach (float seconds in new[] { float.NaN, float.PositiveInfinity, -0.5f })
        {
            Assert.Throws<InvalidOperationException>(() => harness.SetDeltaTime(seconds));
            Assert.Throws<InvalidOperationException>(() => harness.SetUnscaledDeltaTime(seconds));
            Assert.Throws<InvalidOperationException>(() => harness.SetFixedDeltaTime(seconds));
        }
        var zeroFixed = Assert.Throws<InvalidOperationException>(() => harness.SetFixedDeltaTime(0f));
        Assert.Contains("must be positive", zeroFixed.Message);
        harness.SetDeltaTime(0f);
        harness.SetUnscaledDeltaTime(0f);
    }

    [Fact]
    public void An_Update_Runs_OnDisable_And_OnEnable_When_A_Node_Changes_Its_Enabled_State()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        RegisterLifecycleScript(declaredBits: 0);
        var log = new List<string>();
        Node node = harness.Spawn();
        harness.Attach(node, new ScriptHarnessLifecycleScript { Log = log });
        harness.Update();
        log.Clear();

        node.Enabled = false;
        harness.Update();
        Assert.Equal(["OnDisable"], log);
        log.Clear();

        node.Enabled = true;
        harness.Update();
        Assert.Equal(["OnEnable", "Update"], log);
    }

    [Fact]
    public void Destroy_Runs_OnDisable_Then_OnDestroy_And_Refuses_A_Dead_Node()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        RegisterLifecycleScript(declaredBits: 0);
        var log = new List<string>();
        Node node = harness.Spawn();
        harness.Attach(node, new ScriptHarnessLifecycleScript { Log = log });
        harness.Update();
        log.Clear();

        harness.Destroy(node);
        Assert.Equal(["OnDisable", "OnDestroy"], log);
        Assert.False(node.IsAlive);

        var dead = Assert.Throws<InvalidOperationException>(() => harness.Destroy(node));
        Assert.Contains(nameof(StatusCode.EntityDead), dead.Message);
        harness.Update();
        Assert.Equal(["OnDisable", "OnDestroy"], log);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void A_Callback_Reaches_The_World_Only_When_It_Runs_With_It(bool declared)
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        Register<ScriptHarnessNodeCreatingScript>(UpdateBit, declaredBits: declared ? UpdateBit : (ushort)0);
        var script = new ScriptHarnessNodeCreatingScript();
        Node node = harness.Spawn();
        harness.Attach(node, script);

        if (!declared)
        {
            harness.Update();
            Assert.Equal(1, script.NodesCreated);
            return;
        }

        var fault = Assert.Throws<AggregateException>(harness.Update);
        Exception callback = Assert.Single(fault.InnerExceptions);
        Assert.Equal(
            $"`{typeof(ScriptHarnessNodeCreatingScript).FullName}` faulted in Update on node {node.Inner.Bits:X}",
            callback.Message
        );
        var reach = Assert.IsType<InvalidOperationException>(callback.InnerException);
        Assert.Contains("no world pointer set", reach.Message);
        Assert.Equal(0, script.NodesCreated);
    }

    [Fact]
    public void Dispose_Unbinds_The_World_And_Frees_The_Thread_For_Another_Harness()
    {
        if (!HarnessIsAvailable())
            return;
        var harness = new ScriptHarness();
        Assert.Throws<InvalidOperationException>(() => new ScriptHarness());

        harness.Dispose();
        harness.Dispose();

        Assert.Throws<ObjectDisposedException>(harness.Update);
        Assert.Throws<ObjectDisposedException>(() => harness.Spawn());
        var unbound = Assert.Throws<InvalidOperationException>(() => World.CreateNode(NodeDimension.General));
        Assert.Contains("no world pointer set", unbound.Message);
        using var next = new ScriptHarness();
        Assert.True(next.Spawn().IsAlive);
    }

    private static void RegisterLifecycleScript(ushort declaredBits) =>
        Register<ScriptHarnessLifecycleScript>(EveryLifecycleCallback, declaredBits);

    /// <summary>
    /// Register <typeparamref name="T"/> with the harness world, as a game's generated
    /// registration does, with the callbacks <paramref name="declaredBits"/> names declared
    /// to write the script's own state and every other callback world-exclusive.
    /// </summary>
    private static unsafe void Register<T>(ushort callbackMask, ushort declaredBits)
        where T : AcaciaScript, new()
    {
        string name = typeof(T).FullName!;
        byte[] nameBytes = Encoding.UTF8.GetBytes(name);
        ulong typeId = XxHash64.HashToUInt64(nameBytes);
        var scriptType = new ScriptTypeId { Id = typeId };
        fixed (byte* namePtr = nameBytes)
        {
            Assert.Equal(
                StatusCode.Ok,
                NativeMethods.acacia_script_register_type(
                    scriptType,
                    LayoutFingerprint,
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    callbackMask
                )
            );
        }
        ulong* writes = stackalloc ulong[] { ManagedScriptStateDomain, typeId };
        foreach (ushort bit in new[] { AwakeBit, StartBit, UpdateBit, FixedUpdateBit, LateUpdateBit, OnEnableBit })
        {
            if ((declaredBits & bit) == 0)
                continue;
            Assert.Equal(
                StatusCode.Ok,
                NativeMethods.acacia_script_set_lifecycle_descriptor(
                    scriptType,
                    bit,
                    DeclaredAccess,
                    IntPtr.Zero,
                    0,
                    (IntPtr)writes,
                    1
                )
            );
        }
        ScriptRuntime.RegisterManagedScriptFactory<T>(typeId, LayoutFingerprint, name, callbackMask, static () =>
            new T()
        );
    }
}
