using System.IO.Hashing;
using System.Text;
using Acacia.Editor.Testing;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Zones;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

// A harness binds its scripts as the play session's owned handles, which the play mode
// tests count across the process, so it runs with no other test beside it.
[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed partial class ScriptHarnessTests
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
            "acacia_script_harness_insert_resource",
            "acacia_script_register_type",
            "acacia_script_set_lifecycle_descriptor",
            "acacia_script_attach",
            "acacia_node_create_with_dimension"
        );

#if ACACIA_BROWSER
    [Fact]
    public void Browser_Build_Refuses_A_Harness_And_Its_Authoring()
    {
        var harness = Assert.Throws<PlatformNotSupportedException>(() => new ScriptHarness());
        Assert.Contains("ScriptHarness is not supported in a browser build", harness.Message);

        var authoring = Assert.Throws<PlatformNotSupportedException>(() =>
            default(ScriptHarness)!.AddComponent<Zone2D>(null!)
        );
        Assert.Equal(harness.Message, authoring.Message);
    }
#endif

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
    public void Dispose_Releases_Its_Scripts_Unbinds_The_World_And_Frees_The_Thread_For_Another_Harness()
    {
        if (!HarnessIsAvailable())
            return;
        int owned = PlayModeRuntime.ActiveGCHandleCount;
        var harness = new ScriptHarness();
        RegisterLifecycleScript(declaredBits: 0);
        var script = new ScriptHarnessLifecycleScript { Log = [] };
        harness.Attach(harness.Spawn(), script);
        Assert.Equal(owned + 1, PlayModeRuntime.ActiveGCHandleCount);
        Assert.Throws<InvalidOperationException>(() => new ScriptHarness());

        harness.Dispose();
        harness.Dispose();

        Assert.Equal(owned, PlayModeRuntime.ActiveGCHandleCount);

        Assert.Throws<ObjectDisposedException>(harness.Update);
        Assert.Throws<ObjectDisposedException>(() => harness.Spawn());
        var unbound = Assert.Throws<InvalidOperationException>(() => World.CreateNode(NodeDimension.General));
        Assert.Contains("no world pointer set", unbound.Message);
        using var next = new ScriptHarness();
        Assert.True(next.Spawn().IsAlive);
    }

    [Fact]
    public void The_Registration_A_Game_Generates_Reaches_The_Harness_World_Until_It_Is_Disposed()
    {
        if (!HarnessIsAvailable())
            return;
        string name = typeof(ScriptHarnessLifecycleScript).FullName!;
        ulong typeId = XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(name));
        using (new ScriptHarness())
        {
            Assert.True(ScriptRuntime.HasNativeRegistrationHost);
            try
            {
                ScriptRuntime.BeginScriptRegistration();
                ScriptRuntime.RegisterScript(typeId, LayoutFingerprint, name, EveryLifecycleCallback);
            }
            finally
            {
                ZoneDeclarations.Abort();
                ScriptRuntime.ResetFieldMapLoadState();
            }
        }
        Assert.False(ScriptRuntime.ScriptHarnessInstalled);
    }

    [Fact]
    public void The_Constructor_Resolves_The_Engine_To_The_Test_Runtime_The_Runtime_Configuration_Names()
    {
        if (!HarnessIsAvailable())
            return;
        const string setting = "Acacia.Testing.TestRuntimeLibrary";
        string? runtime = NativeFfiFixture.SelectedPath;
        Assert.NotNull(runtime);
        using (new ScriptHarness())
            Assert.False(NativeLibraryResolver.TryGetPluginPath("acacia_ffi", out _));

        AppContext.SetData(setting, runtime);
        try
        {
            using var harness = new ScriptHarness();
            Assert.True(NativeLibraryResolver.TryGetPluginPath("acacia_ffi", out string? registered));
            Assert.Equal(runtime, registered);
        }
        finally
        {
            AppContext.SetData(setting, null);
            NativeLibraryResolver.UnregisterPluginLibrary("acacia_ffi");
        }
    }

    [Fact]
    public void InsertResource_Replaces_The_Settings_Its_Key_Names_As_A_Settings_File_Would()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        Node node = harness.Spawn();
        Assert.Throws<InvalidOperationException>(() => node.AddTag("Enemy.Boss"));

        harness.InsertResource(
            "tags",
            new Dictionary<string, object> { ["tags"] = new object[] { "Enemy", "Enemy.Boss" } }
        );

        node.AddTag("Enemy.Boss");
        Assert.True(node.HasTagOrDescendant("Enemy"));
    }

    [Fact]
    public void InsertResource_Refuses_A_Key_No_Package_Registers_And_Fields_Its_Settings_Refuse()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();

        var unknown = Assert.Throws<InvalidOperationException>(() =>
            harness.InsertResource("no-such-settings", new Dictionary<string, object>())
        );
        Assert.Contains("no-such-settings", unknown.Message);
        var refused = Assert.Throws<InvalidOperationException>(() =>
            harness.InsertResource("tags", new Dictionary<string, object> { ["tags"] = 3L })
        );
        Assert.Contains("InsertResource", refused.Message);
        harness.Dispose();
        Assert.Throws<ObjectDisposedException>(() => harness.InsertResource("tags", new Dictionary<string, object>()));
    }

    [Fact]
    public void InsertResource_LoadsCustomProjectSettings_RejectsUnknownField_AndEvictsOnDispose()
    {
        if (!HarnessIsAvailable())
            return;
        using (var harness = new ScriptHarness())
        {
            ScriptRuntime.RegisterDataType(0x5C21_7A0E_4A11_0042UL, nameof(ScriptHarnessCustomSettings));
            Assert.Equal(1, ProjectSettings.Get<ScriptHarnessCustomSettings>().MaxCombo);
            harness.InsertResource("harness_custom", new Dictionary<string, object> { ["max_combo"] = 9L });
            Assert.Equal(9, ProjectSettings.Get<ScriptHarnessCustomSettings>().MaxCombo);

            var unknown = Assert.Throws<InvalidOperationException>(() =>
                harness.InsertResource(
                    "harness_custom",
                    new Dictionary<string, object> { ["max_combo"] = 9L, ["bogus_field"] = 3L }
                )
            );
            Assert.Contains("bogus_field", unknown.Message);
        }

        Assert.Equal(1, ProjectSettings.Get<ScriptHarnessCustomSettings>().MaxCombo);
    }

    [Fact]
    public void AddComponent_Adds_An_Engine_Component_At_Its_Defaults_As_The_Editor_Does()
    {
        if (!AuthoringIsAvailable())
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D2);
        Assert.Null(node.Get<Zone2D>());

        Zone2D zone = harness.AddComponent<Zone2D>(node);

        Assert.Equal((0, 1f), (zone.Priority, zone.Weight));
        Assert.NotNull(node.Get<Zone2D>());
    }

    [Fact]
    public void AddComponent_Refuses_A_Script_A_Dead_Node_And_A_Disposed_Harness()
    {
        if (!AuthoringIsAvailable())
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D2);

        var script = Assert.Throws<ArgumentException>(() => harness.AddComponent<ScriptHarnessLifecycleScript>(node));
        Assert.Contains("Attach", script.Message);
        harness.Destroy(node);
        var dead = Assert.Throws<InvalidOperationException>(() => harness.AddComponent<Zone2D>(node));
        Assert.Contains(nameof(StatusCode.EntityDead), dead.Message);
        harness.Dispose();
        Assert.Throws<ObjectDisposedException>(() => harness.AddComponent<Zone2D>(node));
    }

    [Fact]
    public void Transform2D_HelpersAndTeleportWorkEndToEnd()
    {
        if (!HarnessIsAvailable())
            return;
        using var harness = new ScriptHarness();
        Node parent = World.CreateNode(NodeDimension.D2);
        Node child = World.CreateNode(NodeDimension.D2);
        child.Reparent(parent, ReparentMode.KeepLocalPose);

        Transform2D pt = Assert.IsType<Transform2D>(parent.Get<Transform2D>());
        Transform2D ct = Assert.IsType<Transform2D>(child.Get<Transform2D>());
        pt.SetLocalTransform(new System.Numerics.Vector2(1f, 2f), MathF.PI * 0.5f, new System.Numerics.Vector2(2f, 2f));
        ct.SetLocalTransform(new System.Numerics.Vector2(0.5f, -1f), 0f, System.Numerics.Vector2.One);

        Assert.True((pt.Right - System.Numerics.Vector2.UnitY).Length() < 1e-4f);
        Assert.True((pt.Up - (-System.Numerics.Vector2.UnitX)).Length() < 1e-4f);

        System.Numerics.Vector2 worldPt = pt.TransformPoint(new System.Numerics.Vector2(0.5f, -1f));
        Assert.True((worldPt - new System.Numerics.Vector2(3f, 3f)).Length() < 1e-4f);
        Assert.True((pt.InverseTransformPoint(worldPt) - new System.Numerics.Vector2(0.5f, -1f)).Length() < 1e-4f);
        Assert.True(
            (pt.TransformDirection(System.Numerics.Vector2.UnitX) - System.Numerics.Vector2.UnitY).Length() < 1e-4f
        );
        Assert.True(
            (pt.InverseTransformDirection(System.Numerics.Vector2.UnitY) - System.Numerics.Vector2.UnitX).Length()
                < 1e-4f
        );

        ct.MoveLocal(new System.Numerics.Vector2(0.5f, 1f));
        Assert.True((ct.LocalPosition - new System.Numerics.Vector2(1f, 0f)).Length() < 1e-4f);

        System.Numerics.Vector2 beforeWorld = ct.WorldPosition;
        ct.MoveWorld(new System.Numerics.Vector2(2f, -4f));
        Assert.True((ct.WorldPosition - (beforeWorld + new System.Numerics.Vector2(2f, -4f))).Length() < 1e-4f);

        ct.RotateLocal(0.25f);
        Assert.True(MathF.Abs(ct.LocalRotation - 0.25f) < 1e-4f);
        float beforeWorldRot = ct.WorldRotation;
        ct.RotateWorld(0.5f);
        Assert.True(MathF.Abs(ct.WorldRotation - (beforeWorldRot + 0.5f)) < 1e-4f);

        System.Numerics.Vector2 target = ct.WorldPosition + new System.Numerics.Vector2(3f, 4f);
        ct.LookAt(target);
        System.Numerics.Vector2 expectedDir = System.Numerics.Vector2.Normalize(target - ct.WorldPosition);
        Assert.True((ct.Right - expectedDir).Length() < 1e-4f);

        float beforeCoincident = ct.WorldRotation;
        ct.LookAt(ct.WorldPosition + new System.Numerics.Vector2(0f, 5e-5f));
        Assert.Equal(beforeCoincident, ct.WorldRotation);

        ct.Teleport(new System.Numerics.Vector2(12f, -7f), 1.1f, new System.Numerics.Vector2(3f, 4f));
        var (pos, rot, scale) = ct.GetLocalTransform();
        Assert.True((pos - new System.Numerics.Vector2(12f, -7f)).Length() < 1e-4f);
        Assert.True(MathF.Abs(rot - 1.1f) < 1e-4f);
        Assert.True((scale - new System.Numerics.Vector2(3f, 4f)).Length() < 1e-4f);
    }

    [Fact]
    public void TargetedEventHandler_DestroyingSelfAndOtherNodeWithWaitingEvents_DoesNotThrowOrDeliver()
    {
        if (!HarnessIsAvailable())
            return;
        Events.ClearForTests();
        try
        {
            using var harness = new ScriptHarness();
            Register<ScriptHarnessTargetedDestroyerScript>(callbackMask: 0, declaredBits: 0);
            Register<ScriptHarnessTargetedReceiverScript>(callbackMask: 0, declaredBits: 0);

            Node selfNode = harness.Spawn();
            Node otherNode = harness.Spawn();
            Node survivorNode = harness.Spawn();

            var destroyer = new ScriptHarnessTargetedDestroyerScript { OtherNode = otherNode };
            var selfCoScript = new ScriptHarnessTargetedReceiverScript();
            var victim = new ScriptHarnessTargetedReceiverScript();
            var survivor = new ScriptHarnessTargetedReceiverScript();

            harness.Attach(selfNode, destroyer);
            harness.Attach(selfNode, selfCoScript);
            harness.Attach(otherNode, victim);
            harness.Attach(survivorNode, survivor);

            Events.SendTo(selfNode, new TargetedDestroyEvent(1));
            Events.SendTo(selfNode, new TargetedDestroyEvent(2));
            Events.SendTo(otherNode, new TargetedDestroyEvent(3));
            Events.SendTo(survivorNode, new TargetedDestroyEvent(4));

            Events.Swap();

            Assert.False(selfNode.IsAlive);
            Assert.False(otherNode.IsAlive);
            Assert.True(survivorNode.IsAlive);
            Assert.Equal([1], destroyer.Received);
            Assert.Empty(selfCoScript.Received);
            Assert.Empty(victim.Received);
            Assert.Equal([4], survivor.Received);
            Assert.Equal(0, Events.ReadFor<TargetedDestroyEvent>(selfNode).Count);
            Assert.Equal(0, Events.ReadFor<TargetedDestroyEvent>(otherNode).Count);
            Assert.Equal(1, Events.ReadFor<TargetedDestroyEvent>(survivorNode).Count);

            Events.Swap();

            Assert.Equal([1], destroyer.Received);
            Assert.Empty(selfCoScript.Received);
            Assert.Empty(victim.Received);
            Assert.Equal([4], survivor.Received);
        }
        finally
        {
            Events.ClearForTests();
        }
    }

    [Fact]
    public void ReadFor_DestroyingNodeMidIteration_KeepsClassEventSpanIntact()
    {
        if (!HarnessIsAvailable())
            return;
        Events.ClearForTests();
        try
        {
            using var harness = new ScriptHarness();
            Register<ScriptHarnessTargetedReaderScript>(UpdateBit, declaredBits: 0);
            Node node = harness.Spawn();
            var reader = new ScriptHarnessTargetedReaderScript();
            harness.Attach(node, reader);

            var first = new TargetedClassEvent("first");
            var second = new TargetedClassEvent("second");
            var third = new TargetedClassEvent("third");

            Events.SendTo(node, first);
            Events.SendTo(node, second);
            Events.SendTo(node, third);
            Events.Swap();

            harness.Update();

            Assert.False(node.IsAlive);
            Assert.Equal(["first", "second", "third"], reader.SeenLabels);
            Assert.Equal(0, Events.ReadFor<TargetedClassEvent>(node).Count);
        }
        finally
        {
            Events.ClearForTests();
        }
    }

    private static bool AuthoringIsAvailable() =>
        HarnessIsAvailable()
        && NativeFfiFixture.IsAvailable("script harness authoring", "acacia_script_harness_add_component");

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

internal readonly record struct TargetedDestroyEvent(int Id);

internal sealed class TargetedClassEvent(string label)
{
    internal string Label { get; } = label;
}

internal sealed partial class ScriptHarnessTargetedReaderScript : AcaciaScript, IUpdate
{
    internal List<string> SeenLabels { get; } = new();

    public void Update()
    {
        foreach (TargetedClassEvent item in Events.ReadFor<TargetedClassEvent>(Node))
        {
            Assert.NotNull(item);
            SeenLabels.Add(item.Label);
            if (SeenLabels.Count == 1)
                Node.Destroy();
        }
    }
}

internal sealed partial class ScriptHarnessTargetedDestroyerScript : AcaciaScript, IHandle<TargetedDestroyEvent>
{
    internal Node? OtherNode { get; set; }
    internal List<int> Received { get; } = new();

    public void Handle(TargetedDestroyEvent value)
    {
        Received.Add(value.Id);
        Node.Destroy();
        OtherNode?.Destroy();
    }
}

internal sealed partial class ScriptHarnessTargetedReceiverScript : AcaciaScript, IHandle<TargetedDestroyEvent>
{
    internal List<int> Received { get; } = new();

    public void Handle(TargetedDestroyEvent value) => Received.Add(value.Id);
}

[ProjectSettings("harness_custom")]
internal sealed partial class ScriptHarnessCustomSettings : AcaciaDataAsset
{
    public int MaxCombo = 1;
}
