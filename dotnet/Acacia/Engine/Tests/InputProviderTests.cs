using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Engine.Rendering;
using Acacia.Shared;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputProviderTests : IDisposable
{
    private readonly NativeInputWorld _world = NativeInputWorld.Install();
    private readonly TestProvider _provider = new();
    private const string Actions =
        """{"maps":{"Gameplay":{"default":true"""
        + ""","actions":{"Fire":{"type":"Button","bindings":[{"path":"Gamepad/South"}]}}}}}""";
    private static InputAction<bool> Fire =>
        new(Input.Input.PrimaryUser, XxHash64.HashUtf8("Gameplay/Fire"), "Gameplay/Fire", InputTypes.Button);

    public InputProviderTests()
    {
        _world.LoadActions(Actions);
        InputProviderRegistration.Register(() => _provider);
        InputProviderRuntime.BeginGeneration();
        Poll();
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
        }
    }

    private void Poll()
    {
        ScriptBridge.InvokeInputProviders();
        _world.PollProviders();
    }

    [Fact]
    public void ProviderDeviceDrivesABoundAction()
    {
        Assert.Equal(1, _provider.Starts);
        Assert.True(_provider.Device.IsConnected);
        _provider.Pressed = true;
        Poll();
        Assert.True(Fire.IsActuated);
        Assert.Equal(2, _provider.Polls);
        _provider.Pressed = false;
        Poll();
        Assert.False(Fire.IsActuated);
    }

    [Fact]
    public void WritesFromAnotherThreadApplyAtTheNextPollInOrder()
    {
        _provider.WriteInPoll = false;
        var path = InputControlPath.Of(GamepadButton.South);
        RunProviderThread(() =>
        {
            _provider.Context.Events.Write(_provider.Device, path, true);
            _provider.Context.Events.Write(_provider.Device, path, false);
            _provider.Context.Events.Write(_provider.Device, path, true);
        });
        Assert.False(Fire.IsActuated);
        var phases = new List<ActionPhase>();
        void Record(in InputActionContext<bool> context) => phases.Add(context.Phase);
        Fire.Started += Record;
        Fire.Canceled += Record;
        Poll();
        InputCallbackDispatcher.DrainAndDispatch();
        Assert.Equal(new[] { ActionPhase.Started, ActionPhase.Canceled, ActionPhase.Started }, phases);
        Assert.True(Fire.IsActuated);
        RunProviderThread(() => _provider.Context.Events.Write(_provider.Device, path, false));
        Assert.True(Fire.IsActuated);
        Poll();
        Assert.False(Fire.IsActuated);
    }

    private static void RunProviderThread(Action write)
    {
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            try
            {
                write();
            }
            catch (Exception error)
            {
                failure = error;
            }
        });
        thread.Start();
        thread.Join();
        Assert.Null(failure);
    }

    [Fact]
    public void ProviderStopsAtPlayExitAndItsDevicesAreRemoved()
    {
        var context = _provider.Context;
        var device = _provider.Device;
        var path = InputControlPath.Of(GamepadButton.South);
        InputSession.End();
        Assert.Equal(1, _provider.Stops);
        _world.PollProviders();
        Assert.False(device.IsConnected);
        Assert.Empty(Input.Input.Devices);
        Assert.Throws<ObjectDisposedException>(() => context.Events.Write(device, path, true));
        InputSession.End();
        Assert.Equal(1, _provider.Stops);
    }

    [Fact]
    public void ProviderDisplayNameAndGlyphReachTheSlot()
    {
        var slot = Fire.Binding(ControlScheme.None);
        Assert.Equal("Confirm", slot.DisplayName);
        Assert.Equal(TestProvider.Icon, slot.Glyph);
        Assert.Equal("Confirm", _provider.Device.DisplayName(slot.Path));
        Input.Input.PrimaryUser.Pair(_provider.Device);
        Input.Input.PrimaryUser.Rumble(0.25f, 0.5f, TimeSpan.FromSeconds(1));
        Poll();
        Assert.Contains(_provider.Rumbles, effect => effect.LowFrequency == 0.25f && effect.HighFrequency == 0.5f);
    }

    [Fact]
    public void DeviceWithAPlatformUserJoinsThatUser()
    {
        var user = Input.Input.AddUser();
        user.Pair(_provider.Device);
        var other = _provider.Context.AddDevice(new(InputLayouts.Gamepad, "Second", new(7)));
        Poll();
        Assert.True(other.TryGetUser(out var owner));
        Assert.Equal(user, owner);
        Assert.Equal(new PlatformUserId(7), user.PlatformUser);
        Assert.Equal(new PlatformUserId(7), other.PlatformUser);
    }

    [Fact]
    public void UsageChangesReachBindingsOnAnAlreadyConnectedDevice()
    {
        _world.LoadActions(
            """{"maps":{"Gameplay":{"default":true"""
                + ""","actions":{"Fire":{"type":"Button","bindings":[{"usage":"Submit"}]}}}}}"""
        );
        _provider.WriteInPoll = false;
        _provider.Context.SetUsage(_provider.Device, InputUsages.Submit, InputControlPath.Of(GamepadButton.East));
        _provider.Context.Events.Write(_provider.Device, InputControlPath.Of(GamepadButton.East), true);
        Poll();
        Assert.True(Fire.IsActuated);
        Assert.Equal(InputControlPath.Of(GamepadButton.East), Fire.Binding(ControlScheme.None).Path);
    }

    [Fact]
    public void EndingDuringProviderConstructionDoesNotStartAnOrphan()
    {
        InputSession.End();
        var provider = new TestProvider();
        InputProviderRegistration.Register(() =>
        {
            InputSession.End();
            return provider;
        });
        InputProviderRuntime.BeginGeneration();
        Assert.Equal(0, provider.Starts);
        Assert.Empty(Input.Input.Devices);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void EndingDuringProviderCallbacksClosesTheSnapshot(bool inDisplay)
    {
        if (inDisplay)
            _provider.OnDisplay = InputSession.End;
        else
            _provider.OnPoll = InputSession.End;
        Poll();
        Assert.Equal(1, _provider.Stops);
        Assert.Empty(Input.Input.Devices);
        Assert.False(Fire.IsActuated);
    }

    [Fact]
    public void RemovingADeviceDuringDisplayDoesNotInvalidateTheSnapshot()
    {
        _provider.OnDisplay = () => _provider.Context.RemoveDevice(_provider.Device);
        Poll();
        Assert.Empty(Input.Input.Devices);
    }

    [Fact]
    public void ReentrantPollDoesNotDrainWritesTwice()
    {
        _provider.OnPoll = ScriptBridge.InvokeInputProviders;
        _provider.Pressed = true;
        Poll();
        Assert.Equal(2, _provider.Polls);
        Assert.True(Fire.IsActuated);
    }

    [Fact]
    public void WritesAndUsageAssignmentsRejectWrongDevicesAndKinds()
    {
        var south = InputControlPath.Of(GamepadButton.South);
        Assert.Throws<ArgumentException>(() => _provider.Context.Events.Write(_provider.Device, south, 1f));
        Assert.Throws<ArgumentException>(() => _provider.Context.Events.Write(default, south, true));
        Assert.Throws<InvalidOperationException>(() =>
            _provider.Context.SetUsage(_provider.Device, InputUsages.Submit, InputControlPath.Of(GamepadStick.Left))
        );
        _provider.Context.RemoveDevice(_provider.Device);
        Assert.Throws<ArgumentException>(() => _provider.Context.Events.Write(_provider.Device, south, true));
    }

    private sealed class TestProvider : InputDeviceProvider
    {
        internal static readonly AssetRef<TextureAsset> Icon = AssetRef<TextureAsset>.From(
            Guid.Parse("00000000-0000-0000-0000-000000000007")
        );
        internal InputProviderContext Context = null!;
        internal InputDevice Device;
        internal int Starts,
            Stops,
            Polls;
        internal bool Pressed,
            WriteInPoll = true;
        internal Action? OnPoll,
            OnDisplay;
        internal readonly List<RumbleEffect> Rumbles = new();

        protected internal override void Start(InputProviderContext context)
        {
            Starts++;
            Context = context;
            Device = context.AddDevice(new(InputLayouts.Gamepad, "Managed pad", new(7)));
        }

        protected internal override void Stop() => Stops++;

        protected internal override void Poll()
        {
            Polls++;
            OnPoll?.Invoke();
            if (Context.IsClosed)
                return;
            if (WriteInPoll)
                Context.Events.Write(Device, InputControlPath.Of(GamepadButton.South), Pressed);
        }

        protected internal override string? DisplayName(InputDevice device, InputControlPath path)
        {
            Assert.True(path.Layout.IsValid);
            OnDisplay?.Invoke();
            return path == InputControlPath.Of(GamepadButton.South) ? "Confirm" : null;
        }

        protected internal override AssetRef<TextureAsset>? Glyph(InputDevice device, InputControlPath path) =>
            path == InputControlPath.Of(GamepadButton.South) ? Icon : null;

        protected internal override void Rumble(InputDevice device, in RumbleEffect effect) => Rumbles.Add(effect);
    }
}
