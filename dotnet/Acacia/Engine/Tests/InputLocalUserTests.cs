using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Shared;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputLocalUserTests : IDisposable
{
    private readonly NativeInputWorld _world = NativeInputWorld.Install();
    private const string Pads =
        """[{"id":7,"layout":"Gamepad","name":"First"},{"id":9,"layout":"Gamepad","name":"Second"}]""";
    private const string Actions =
        """{"maps":{"Gameplay":{"actions":{"Jump":{"type":"Button","bindings":[{"path":"Gamepad/South"}]}}}}}""";

    public InputLocalUserTests() => ManagedServiceStartGate.BeginGeneration(static () => true, static () => { });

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

    private void Frame(string events = "[]") =>
        _world.DeviceFrame("{\"devices\":" + Pads + ",\"events\":" + events + "}");

    private InputAction<bool> Jump(InputUser user)
    {
        _ = user.PushContext(new InputActionMap(XxHash64.HashUtf8("Gameplay"), "Gameplay"));
        return new(user, XxHash64.HashUtf8("Gameplay/Jump"), "Gameplay/Jump", InputTypes.Button);
    }

    [Fact]
    public void UnpairedPadPressRaisesUnpairedDeviceUsed()
    {
        Frame();
        var uses = new List<InputUnpairedDeviceUse>();
        void Join(in InputUnpairedDeviceUse use)
        {
            uses.Add(use);
            Input.Input.AddUser().Pair(use.Device);
        }
        Input.Input.UnpairedDeviceUsed += Join;
        Frame("""[{"device":9,"path":"Gamepad/South","button":true}]""");
        InputDeviceEventDispatcher.DrainAndDispatch();
        InputDeviceEventDispatcher.DrainAndDispatch();
        var use = Assert.Single(uses);
        Assert.Equal(new InputDeviceId(9), use.Device.Id);
        Assert.Equal(InputControlPath.Of(GamepadButton.South), use.Control);
        Assert.Equal(2, Input.Input.Users.Count);
        Assert.Equal(use.Device, Assert.Single(Input.Input.Users[1].PairedDevices));
        Frame();
        InputDeviceEventDispatcher.DrainAndDispatch();
        Frame("""[{"device":9,"path":"Gamepad/South","button":false}]""");
        InputDeviceEventDispatcher.DrainAndDispatch();
        Frame("""[{"device":9,"path":"Gamepad/South","button":true}]""");
        InputDeviceEventDispatcher.DrainAndDispatch();
        Assert.Single(uses);
    }

    [Fact]
    public void PairedPadDrivesOnlyItsUser()
    {
        _world.LoadActions(Actions);
        Frame();
        var second = Input.Input.AddUser();
        second.Pair(Input.Input.Devices[1]);
        var primaryJump = Jump(Input.Input.PrimaryUser);
        var secondJump = Jump(second);
        Frame("""[{"device":9,"path":"Gamepad/South","button":true}]""");
        Assert.True(secondJump.IsActuated);
        Assert.False(primaryJump.IsActuated);
        Assert.True(Input.Input.Devices[1].TryGetUser(out var owner));
        Assert.Equal(second, owner);
        second.Unpair(Input.Input.Devices[1]);
        Assert.Empty(second.PairedDevices);
        Assert.False(Input.Input.Devices[1].TryGetUser(out _));
    }

    [Fact]
    public void PrimaryUserStopsReadingOtherDevicesAfterPair()
    {
        _world.LoadActions(Actions);
        Frame();
        var jump = Jump(Input.Input.PrimaryUser);
        Frame("""[{"device":9,"path":"Gamepad/South","button":true}]""");
        Assert.True(jump.IsActuated);
        Input.Input.PrimaryUser.Pair(Input.Input.Devices[0]);
        Frame("""[{"device":9,"path":"Gamepad/South","button":false}]""");
        Frame("""[{"device":9,"path":"Gamepad/South","button":true}]""");
        Assert.False(jump.IsActuated);
        Frame("""[{"device":7,"path":"Gamepad/South","button":true}]""");
        Assert.True(jump.IsActuated);
    }

    [Fact]
    public void DeviceChangesKeepTheDisconnectedDescription()
    {
        var changes = new List<InputDeviceChange>();
        void Changed(in InputDeviceChange change) => changes.Add(change);
        Input.Input.DeviceChanged += Changed;
        _world.DeviceFrame("""{"devices":[{"id":7,"layout":"TestPad","name":"Studio","platform_user":42}]}""");
        InputDeviceEventDispatcher.DrainAndDispatch();
        Assert.True(Assert.Single(changes).Device.IsConnected);
        Input.Input.PrimaryUser.Pair(changes[0].Device);
        Assert.Equal(new PlatformUserId(42), Input.Input.PrimaryUser.PlatformUser);
        _world.DeviceFrame("""{"devices":[]}""");
        InputDeviceEventDispatcher.DrainAndDispatch();
        Assert.Equal(2, changes.Count);
        Assert.Equal(InputDeviceChangeKind.Connected, changes[0].Kind);
        Assert.Equal(InputDeviceChangeKind.Disconnected, changes[1].Kind);
        Assert.Equal(changes[0].Device, changes[1].Device);
        Assert.Equal("Studio", changes[1].Device.Name);
        Assert.Equal(new PlatformUserId(42), changes[1].Device.PlatformUser);
        Assert.True(changes[1].Device.Is(InputLayouts.Gamepad));
        Assert.False(changes[1].Device.IsConnected);
        Input.Input.DeviceChanged -= Changed;
    }

    [Fact]
    public void RemovingAUserLeavesThePrimaryAndInvalidatesTheHandle()
    {
        var second = Input.Input.AddUser();
        Assert.True(second.IsValid);
        Input.Input.RemoveUser(second);
        Assert.False(second.IsValid);
        Assert.Equal(Input.Input.PrimaryUser, Assert.Single(Input.Input.Users));
        Assert.Equal(
            InputUserError.PrimaryRemoval,
            Assert.Throws<InputUserException>(() => Input.Input.RemoveUser(Input.Input.PrimaryUser)).Error
        );
    }

    [Fact]
    public void SchemeChangesGoOnlyToTheirUser()
    {
        _world.DeclareScheme("first");
        _world.DeclareScheme("second");
        var second = Input.Input.AddUser();
        var primaryChanges = new List<ControlSchemeChanged>();
        var secondChanges = new List<ControlSchemeChanged>();
        void PrimaryChanged(in ControlSchemeChanged change) => primaryChanges.Add(change);
        void SecondChanged(in ControlSchemeChanged change) => secondChanges.Add(change);
        Input.Input.PrimaryUser.SchemeChanged += PrimaryChanged;
        second.SchemeChanged += SecondChanged;
        _world.SetScheme(Input.Input.PrimaryUser, ControlScheme.FromName("first"));
        _world.SetScheme(second, ControlScheme.FromName("second"));
        _world.AdvanceFrame();
        SchemeChangedDispatcher.DrainAndDispatch();
        Assert.Equal(Input.Input.PrimaryUser, Assert.Single(primaryChanges).User);
        Assert.Equal(second, Assert.Single(secondChanges).User);
        Assert.Equal("first", Input.Input.PrimaryUser.Scheme.Name);
        Assert.Equal("second", second.Scheme.Name);
    }

    [Fact]
    public void DeviceHandlersCanUnsubscribeAndDrainAgain()
    {
        var calls = new List<string>();
        InputDeviceChangedHandler? first = null;
        void Later(in InputDeviceChange change) => calls.Add("later");
        first = (in InputDeviceChange change) =>
        {
            calls.Add("first");
            Input.Input.DeviceChanged -= first;
            Input.Input.DeviceChanged += Later;
            InputDeviceEventDispatcher.DrainAndDispatch();
        };
        Input.Input.DeviceChanged += first;
        Frame();
        InputDeviceEventDispatcher.DrainAndDispatch();
        Assert.Equal(new[] { "first", "later" }, calls);
    }

    [Fact]
    public void EndingTheSessionInsideADeviceHandlerDropsTheRestOfTheBatch()
    {
        int oldCalls = 0;
        int newCalls = 0;
        void NewHandler(in InputDeviceChange change) => newCalls++;
        void End(in InputDeviceChange change)
        {
            oldCalls++;
            InputSession.End();
            Input.Input.DeviceChanged += NewHandler;
        }
        Input.Input.DeviceChanged += End;
        Frame();
        InputDeviceEventDispatcher.DrainAndDispatch();
        InputDeviceEventDispatcher.DrainAndDispatch();
        Assert.Equal(1, oldCalls);
        Assert.Equal(0, newCalls);
        _world.DeviceFrame("""{"devices":[]}""");
        InputDeviceEventDispatcher.DrainAndDispatch();
        Assert.Equal(2, newCalls);
    }

    [Fact]
    public void EndingTheSessionInOneUsersSchemeHandlerDropsEveryUsersOldChanges()
    {
        _world.DeclareScheme("first");
        var second = Input.Input.AddUser();
        int newCalls = 0;
        void NewHandler(in ControlSchemeChanged change) => newCalls++;
        void End(in ControlSchemeChanged change)
        {
            InputSession.End();
            second.SchemeChanged += NewHandler;
        }
        Input.Input.PrimaryUser.SchemeChanged += End;
        _world.SetScheme(Input.Input.PrimaryUser, ControlScheme.FromName("first"));
        _world.SetScheme(second, ControlScheme.FromName("first"));
        _world.AdvanceFrame();
        SchemeChangedDispatcher.DrainAndDispatch();
        SchemeChangedDispatcher.DrainAndDispatch();
        Assert.Equal(0, newCalls);
        Assert.True(second.IsValid);
    }

    [Fact]
    public void IdleUserEventDispatchAllocatesNothing()
    {
        Frame();
        InputDeviceEventDispatcher.DrainAndDispatch();
        for (int i = 0; i < 10; i++)
        {
            SchemeChangedDispatcher.DrainAndDispatch();
            InputRebindDispatcher.DrainAndDispatch();
        }
        long before = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 100; i++)
        {
            InputDeviceEventDispatcher.DrainAndDispatch();
            SchemeChangedDispatcher.DrainAndDispatch();
            InputRebindDispatcher.DrainAndDispatch();
        }
        Assert.Equal(0, GC.GetAllocatedBytesForCurrentThread() - before);
    }
}
