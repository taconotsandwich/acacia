using Acacia.Engine.CompilerServices;
using Acacia.Shared;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class InputBindingTests
{
    [Fact]
    public void ReplacementTimeoutCancelAndUserRemovalFinishOnce()
    {
        Keys();
        var slot = Action("Jump").Binding(ControlScheme.None);
        var changes = new List<InputRebindStatus>();
        void Finished(in InputRebind rebind) => changes.Add(rebind.Status);
        Input.PrimaryUser.RebindFinished += Finished;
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
        var user = Input.AddUser();
        user.RebindFinished += Finished;
        var other = new InputAction<bool>(user, XxHash64.HashUtf8("Gameplay/Jump"), "Gameplay/Jump", InputTypes.Button)
            .Binding(ControlScheme.None)
            .StartRebind();
        Input.RemoveUser(user);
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
            Input.PrimaryUser.RebindFinished -= first;
            Input.PrimaryUser.RebindFinished += Later;
            slot.StartRebind().Cancel();
            InputRebindDispatcher.DrainAndDispatch();
        };
        Input.PrimaryUser.RebindFinished += first;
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
            Input.PrimaryUser.RebindFinished += New;
        }
        Input.PrimaryUser.RebindFinished += End;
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
        Input.PrimaryUser.RebindFinished += listener.Finished;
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
        Assert.True(Input.PrimaryUser.Bindings.TryFindConflict(jump, forward.Path, out var conflict));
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
        Assert.Equal(glyph, Input.Devices[0].Glyph(slot.Path));
        var other = Input.AddUser();
        other.Pair(Input.Devices[0]);
        Assert.Equal(InputControlPath.None, slot.Path);
        Input.RemoveUser(other);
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
        Input.PrimaryUser.Bindings.Load(mixed);
        var snapshot = Input.PrimaryUser.Bindings.Save();
        Input.PrimaryUser.Bindings.ResetAll();
        Assert.Equal(1, snapshot.Count);
        Assert.Contains("Keyboard/Enter", snapshot.ToToml());
        Assert.False(default(InputBindingSlot).IsValid);
        Assert.False(default(InputRebind).IsValid);
        Assert.Throws<InvalidOperationException>(() => default(InputBindingSlot).Reset());
        Assert.Throws<ArgumentOutOfRangeException>(() => Action("Jump").Binding(ControlScheme.None, -1));
    }
}
