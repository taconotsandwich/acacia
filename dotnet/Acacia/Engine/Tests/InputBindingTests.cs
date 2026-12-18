using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Engine.Rendering;
using Acacia.Shared;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class InputBindingTests : IDisposable
{
    private readonly NativeInputWorld _world = NativeInputWorld.Install();
    private const string Keyboard = """[{"id":7,"layout":"Keyboard","name":"Keys","labels":{"KeyW":"Z"}}]""";
    private const string Pad =
        """[{"id":9,"layout":"Gamepad","name":"Pad","display_names":{"Gamepad/South":"Cross"}}]""";
    private const string Actions =
        """{"maps":{"Gameplay":{"default":true,"actions":{"""
        + "\"Jump\":"
        + """{"type":"Button","bindings":[{"id":"primary","path":"Keyboard/Space"}]}"""
        + ""","Fire":{"type":"Button","bindings":[{"path":"Gamepad/South"}]}"""
        + ""","Forward":{"type":"Button","bindings":[{"path":"Keyboard/KeyW"}]}}}}}""";

    public InputBindingTests()
    {
        ManagedServiceStartGate.BeginGeneration(static () => true, static () => { });
        _world.LoadActions(Actions);
    }

    public void Dispose()
    {
        try
        {
            InputSession.End();
        }
        finally
        {
            _world.Dispose();
            ManagedServiceStartGate.ResetForTests();
        }
    }

    private static InputAction<bool> Action(string name) =>
        new(Input.Input.PrimaryUser, XxHash64.HashUtf8("Gameplay/" + name), "Gameplay/" + name, InputTypes.Button);

    private void Keys(string events = "[]") =>
        _world.DeviceFrame("{\"devices\":" + Keyboard + ",\"events\":" + events + "}");

    [Fact]
    public void RebindJumpToEnterSurvivesSaveAndLoad()
    {
        Keys();
        var action = Action("Jump");
        var slot = action.Binding(ControlScheme.None);
        Assert.Equal(1, action.BindingCount(ControlScheme.None));
        var finished = new List<InputRebind>();
        void Finish(in InputRebind rebind) => finished.Add(rebind);
        Input.Input.PrimaryUser.RebindFinished += Finish;
        var rebind = slot.StartRebind();
        Assert.Equal(InputRebindStatus.Listening, rebind.Status);
        Keys("""[{"device":7,"path":"Keyboard/Enter","button":true}]""");
        InputRebindDispatcher.DrainAndDispatch();
        InputRebindDispatcher.DrainAndDispatch();
        Assert.Equal(InputRebindStatus.Completed, Assert.Single(finished).Status);
        Assert.Equal(InputControlPath.Of(Key.Enter), rebind.Candidate);
        Assert.False(action.IsActuated);
        var saved = Input.Input.PrimaryUser.Bindings.Save();
        Assert.Equal(1, saved.Count);
        Input.Input.PrimaryUser.Bindings.ResetAll();
        Assert.Equal(InputControlPath.Of(Key.Space), slot.Path);
        Input.Input.PrimaryUser.Bindings.Load(InputBindingOverrides.Parse(saved.ToToml()));
        Assert.Equal(InputControlPath.Of(Key.Enter), slot.Path);
        Keys("""[{"device":7,"path":"Keyboard/Enter","button":false}]""");
        Assert.False(action.IsActuated);
        Keys("""[{"device":7,"path":"Keyboard/Enter","button":true}]""");
        Assert.True(action.IsActuated);
    }

    [Fact]
    public void OverrideKeyNamesTheBindingId()
    {
        var slot = Action("Jump").Binding(ControlScheme.None);
        slot.Override(InputControlPath.Of(Key.Enter));
        Assert.Contains("Gameplay/Jump@#primary", Input.Input.PrimaryUser.Bindings.Save().ToToml());
        _world.LoadActions(
            Actions.Replace(
                "[{\"id\":\"primary\",\"path\":\"Keyboard/Space\"}]",
                "[{\"path\":\"Keyboard/KeyJ\"},{\"id\":\"primary\",\"path\":\"Keyboard/Space\"}]"
            )
        );
        Assert.Equal(1, slot.Index);
        Assert.Equal(slot, Action("Jump").Binding(ControlScheme.None, 1));
        Assert.Equal(InputControlPath.Of(Key.Enter), slot.Path);
    }

    [Fact]
    public void SlotDisplayNameComesFromTheProvider()
    {
        _world.DeviceFrame("{\"devices\":" + Pad + "}");
        var slot = Action("Fire").Binding(ControlScheme.None);
        Assert.Equal("Cross", slot.DisplayName);
        Assert.Equal("Cross", Input.Input.Devices[0].DisplayName(slot.Path));
        Assert.Null(slot.Glyph);
        _world.DeviceFrame("""{"devices":[]}""");
        Assert.Equal("South", slot.DisplayName);
    }

    [Fact]
    public void KeySlotDisplayNameFollowsTheInstalledLabels()
    {
        Keys();
        Assert.Equal("Z", Action("Forward").Binding(ControlScheme.None).DisplayName);
        Assert.Equal("Z", global::Acacia.Engine.Input.Keyboard.Current.DisplayName(Key.KeyW));
        _world.DeviceFrame("""{"devices":[]}""");
        Assert.Equal("KeyW", Action("Forward").Binding(ControlScheme.None).DisplayName);
    }

    [Fact]
    public void ReplacementTimeoutCancelAndUserRemovalFinishOnce()
    {
        Keys();
        var slot = Action("Jump").Binding(ControlScheme.None);
        var changes = new List<InputRebindStatus>();
        void Finished(in InputRebind rebind) => changes.Add(rebind.Status);
        Input.Input.PrimaryUser.RebindFinished += Finished;
        var first = slot.StartRebind();
        var second = slot.StartRebind(new(Timeout: TimeSpan.FromMilliseconds(1)));
        Keys();
        InputRebindDispatcher.DrainAndDispatch();
        var third = slot.StartRebind();
        third.Cancel();
        third.Cancel();
        InputRebindDispatcher.DrainAndDispatch();
        InputRebindDispatcher.DrainAndDispatch();
        Assert.Equal(InputRebindStatus.Canceled, first.Status);
        Assert.Equal(InputRebindStatus.TimedOut, second.Status);
        Assert.Equal(
            new[] { InputRebindStatus.Canceled, InputRebindStatus.TimedOut, InputRebindStatus.Canceled },
            changes
        );
        var user = Input.Input.AddUser();
        user.RebindFinished += Finished;
        var other = new InputAction<bool>(user, XxHash64.HashUtf8("Gameplay/Jump"), "Gameplay/Jump", InputTypes.Button)
            .Binding(ControlScheme.None)
            .StartRebind();
        Input.Input.RemoveUser(user);
        InputRebindDispatcher.DrainAndDispatch();
        Assert.False(other.IsValid);
        Assert.Equal(InputRebindStatus.Canceled, changes[^1]);
        Assert.Equal(4, changes.Count);
    }

    [Fact]
    public void RebindCallbackCanReplaceItsSubscriptionAndStartAnotherOperation()
    {
        var slot = Action("Jump").Binding(ControlScheme.None);
        var calls = new List<string>();
        InputRebindHandler? first = null;
        void Later(in InputRebind rebind) => calls.Add("later");
        first = (in InputRebind rebind) =>
        {
            calls.Add("first");
            Input.Input.PrimaryUser.RebindFinished -= first;
            Input.Input.PrimaryUser.RebindFinished += Later;
            slot.StartRebind().Cancel();
            InputRebindDispatcher.DrainAndDispatch();
        };
        Input.Input.PrimaryUser.RebindFinished += first;
        slot.StartRebind().Cancel();
        InputRebindDispatcher.DrainAndDispatch();
        InputRebindDispatcher.DrainAndDispatch();
        Assert.Equal(new[] { "first", "later" }, calls);
    }

    [Fact]
    public void EndingARebindCallbackDropsTheOldBatchAndCancelsLiveOperations()
    {
        var slot = Action("Jump").Binding(ControlScheme.None);
        int oldCalls = 0,
            newCalls = 0;
        void New(in InputRebind rebind) => newCalls++;
        void End(in InputRebind rebind)
        {
            oldCalls++;
            InputSession.End();
            Input.Input.PrimaryUser.RebindFinished += New;
        }
        Input.Input.PrimaryUser.RebindFinished += End;
        var first = slot.StartRebind();
        var second = slot.StartRebind();
        var live = slot.StartRebind();
        InputRebindDispatcher.DrainAndDispatch();
        InputRebindDispatcher.DrainAndDispatch();
        Assert.Equal(1, oldCalls);
        Assert.Equal(0, newCalls);
        Assert.False(first.IsValid);
        Assert.False(second.IsValid);
        Assert.False(live.IsValid);
        Assert.Equal(InputRebindStatus.Canceled, live.Status);
        var replacement = slot.StartRebind();
        replacement.Cancel();
        InputRebindDispatcher.DrainAndDispatch();
        Assert.Equal(1, newCalls);
    }

    [Fact]
    public void AssetReloadCancelsTheRebindAndPreservesTheSavedOverride()
    {
        var slot = Action("Jump").Binding(ControlScheme.None);
        slot.Override(InputControlPath.Of(Key.Enter));
        var rebind = slot.StartRebind();
        _world.LoadActions(Actions);
        Assert.Equal(InputRebindStatus.Canceled, rebind.Status);
        Assert.Equal(InputControlPath.Of(Key.Enter), slot.Path);
        InputSession.End();
        Assert.False(rebind.IsValid);
        Assert.Equal(InputControlPath.Of(Key.Enter), slot.Path);
    }

    [Fact]
    public void RebindHandlersFollowScriptEnableAndDestroyLifetime()
    {
        using var scripts = new InputHandlerOwnershipTests.LiveScripts();
        var listener = new RebindListenerScript();
        ulong handle = scripts.Add(listener);
        scripts.Enable(handle);
        Input.Input.PrimaryUser.RebindFinished += listener.Finished;
        var slot = Action("Jump").Binding(ControlScheme.None);
        void Finish()
        {
            slot.StartRebind().Cancel();
            InputRebindDispatcher.DrainAndDispatch();
        }
        Finish();
        scripts.Disable(handle);
        Finish();
        scripts.Enable(handle);
        Finish();
        var warnings = new List<string>();
        var sink = InputHandlerTable.WarningSink;
        InputHandlerTable.WarningSink = warnings.Add;
        try
        {
            scripts.Destroy(handle);
            Finish();
            Finish();
        }
        finally
        {
            InputHandlerTable.WarningSink = sink;
        }
        Assert.Equal(2, listener.Calls);
        Assert.Single(warnings);
    }

    [Fact]
    public void ConflictsReturnStableSlotsAndSwapTheOldPath()
    {
        Keys();
        var jump = Action("Jump").Binding(ControlScheme.None);
        var forward = Action("Forward").Binding(ControlScheme.None);
        Assert.True(Input.Input.PrimaryUser.Bindings.TryFindConflict(jump, forward.Path, out var conflict));
        Assert.Equal(forward, conflict);
        Assert.Equal("Gameplay/Forward", conflict.Action.Path);
        var rejected = jump.StartRebind();
        Keys("""[{"device":7,"path":"Keyboard/KeyW","button":true}]""");
        Assert.Equal(InputRebindStatus.Rejected, rejected.Status);
        Assert.Equal(InputControlPath.Of(Key.KeyW), rejected.Candidate);
        Keys("""[{"device":7,"path":"Keyboard/KeyW","button":false}]""");
        var swapped = jump.StartRebind(new(Conflicts: InputConflictPolicy.Swap));
        Keys("""[{"device":7,"path":"Keyboard/KeyW","button":true}]""");
        Assert.Equal(InputRebindStatus.Completed, swapped.Status);
        Assert.Equal(forward, swapped.SwappedWith);
        Assert.Equal(InputControlPath.Of(Key.Space), forward.Path);
        Assert.Equal(InputControlPath.Of(Key.KeyW), jump.Path);
    }

    [Fact]
    public void UsageSlotsFollowTheUsersDeviceAndProviderMetadata()
    {
        _world.LoadActions(Actions.Replace("\"path\":\"Gamepad/South\"", "\"usage\":\"Submit\""));
        _world.DeviceFrame(
            """{"devices":[{"id":9,"layout":"Gamepad","name":"Pad","usages":{"Submit":"Gamepad/East"}"""
                + ""","display_names":{"Gamepad/East":"Circle"}"""
                + ""","glyphs":{"Gamepad/East":"12345678-1234-5678-1234-567812345678"}}]}"""
        );
        var slot = Action("Fire").Binding(ControlScheme.None);
        Assert.Equal(InputUsages.Submit, slot.Usage);
        Assert.Equal(InputControlPath.None, slot.DefaultPath);
        Assert.Equal(InputControlPath.Of(GamepadButton.East), slot.Path);
        Assert.Equal("Circle", slot.DisplayName);
        var glyph = AssetRef<TextureAsset>.From(Guid.Parse("12345678-1234-5678-1234-567812345678"));
        Assert.Equal(glyph, slot.Glyph);
        Assert.Equal(glyph, Input.Input.Devices[0].Glyph(slot.Path));
        var other = Input.Input.AddUser();
        other.Pair(Input.Input.Devices[0]);
        Assert.Equal(InputControlPath.None, slot.Path);
        Input.Input.RemoveUser(other);
        slot.Override(InputControlPath.Of(Key.Enter));
        Assert.True(slot.IsOverridden);
        Assert.Equal(InputControlPath.Of(Key.Enter), slot.Path);
        slot.Reset();
        Assert.Equal(InputControlPath.Of(GamepadButton.East), slot.Path);
    }

    [Fact]
    public void MalformedOverrideTextReportsIssuesAndTheSnapshotStaysImmutable()
    {
        Assert.NotEmpty(InputBindingOverrides.Parse("").Issues);
        var bad = InputBindingOverrides.Parse("not = [valid");
        Assert.Equal(0, bad.Count);
        Assert.NotEmpty(bad.Issues);
        var mixed = InputBindingOverrides.Parse(
            """
            [overrides]
            "Gameplay/Jump@#primary" = "Keyboard/Enter"
            "Missing/Action@#0" = "Keyboard/Space"
            """
        );
        Assert.Equal(1, mixed.Count);
        Assert.Single(mixed.Issues);
        Input.Input.PrimaryUser.Bindings.Load(mixed);
        var snapshot = Input.Input.PrimaryUser.Bindings.Save();
        Input.Input.PrimaryUser.Bindings.ResetAll();
        Assert.Equal(1, snapshot.Count);
        Assert.Contains("Keyboard/Enter", snapshot.ToToml());
        Assert.False(default(InputBindingSlot).IsValid);
        Assert.False(default(InputRebind).IsValid);
        Assert.Throws<InvalidOperationException>(() => default(InputBindingSlot).Reset());
        Assert.Throws<ArgumentOutOfRangeException>(() => Action("Jump").Binding(ControlScheme.None, -1));
    }
}
