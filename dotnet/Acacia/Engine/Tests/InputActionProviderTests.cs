using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Shared;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputActionProviderTests : IDisposable
{
    private readonly NativeInputWorld _world = NativeInputWorld.Install();
    private readonly ActionProvider _provider = new();
    private const string Actions =
        """{"maps":{"Gameplay":{"default":true,"actions":{"Fire":{"type":"But"""
        + """ton","bindings":[{"path":"Gamepad/South"}]}}},"Menu":{"actions":{"Select":{"type":"Button"}}}}}""";

    private static InputAction<bool> Fire(InputUser user) =>
        new(user, XxHash64.HashUtf8("Gameplay/Fire"), "Gameplay/Fire", InputTypes.Button);

    public InputActionProviderTests()
    {
        ManagedServiceStartGate.BeginGeneration(static () => true, static () => { });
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
            ManagedServiceStartGate.ResetForTests();
        }
    }

    private void Poll()
    {
        ScriptBridge.InvokeInputProviders();
        _world.PollProviders();
        ScriptBridge.InvokeSwapEvents();
    }

    [Fact]
    public void ActionModeProviderDrivesActionsAndBindingsAreSkipped()
    {
        var user = Input.Input.PrimaryUser;
        Assert.False(Fire(user).IsActuated);
        _provider.Context.Events.WriteAction(user, Fire(user).Untyped, InputValue.FromButton(true));
        Poll();
        Assert.True(Fire(user).IsActuated);
        _provider.Context.Events.WriteAction(user, Fire(user).Untyped, InputValue.FromButton(false));
        Poll();
        Assert.False(Fire(user).IsActuated);
        var bound = new OtherProvider(InputResolution.Bindings);
        InputProviderRegistration.Register(() => bound);
        Poll();
        Assert.True(Fire(user).IsActuated);
        Assert.Throws<InvalidOperationException>(() =>
            bound.Context.Events.WriteAction(user, Fire(user).Untyped, InputValue.FromButton(true))
        );
    }

    [Fact]
    public void PushingAContextReportsTheUsersActiveMaps()
    {
        var user = Input.Input.PrimaryUser;
        _provider.Context.AddDevice(new(InputLayouts.Gamepad, "Second action device"));
        Poll();
        _provider.Reports.Clear();
        var menu = new InputActionMap(XxHash64.HashUtf8("Menu"), "Menu");
        var context = user.PushContext(menu, 7, InputBlocking.None);
        Poll();
        var report = Assert.Single(_provider.Reports);
        Assert.Equal(user, report.User);
        Assert.Equal(new[] { "Menu", "Gameplay" }, report.Maps.Select(map => map.Name));
        Assert.Equal(menu, report.Maps[0]);
        Poll();
        Assert.Single(_provider.Reports);
        context.Pop();
        Poll();
        Assert.Equal(new[] { "Gameplay" }, _provider.Reports.Last().Maps.Select(map => map.Name));
    }

    [Fact]
    public void ProviderPanelCanReenterInputAndFallsThroughWhenUnavailable()
    {
        var second = new OtherProvider(InputResolution.Actions);
        InputProviderRegistration.Register(() => second);
        Poll();
        _provider.OnPanel = user =>
        {
            Assert.True(user.IsValid);
            Assert.False(user.OpenBindingPanel());
            return false;
        };
        second.OnPanel = user =>
        {
            Assert.True(user.IsValid);
            user.Pair(second.Device);
            return true;
        };
        Assert.True(Input.Input.PrimaryUser.OpenBindingPanel());
        Assert.Equal(1, _provider.Panels);
        Assert.Equal(1, second.Panels);
        _provider.OnPanel = _ => false;
        second.OnPanel = _ => false;
        Assert.False(Input.Input.PrimaryUser.OpenBindingPanel());
    }

    [Fact]
    public void EndingPlayInAPanelDoesNotCallAnotherManagedProvider()
    {
        var second = new OtherProvider(InputResolution.Actions);
        InputProviderRegistration.Register(() => second);
        Poll();
        _provider.OnPanel = _ =>
        {
            InputSession.End();
            return false;
        };
        second.OnPanel = _ => throw new InvalidOperationException("provider survived play exit");
        Assert.False(Input.Input.PrimaryUser.OpenBindingPanel());
        Assert.Equal(0, second.Panels);
        _world.PollProviders();
        Assert.Empty(Input.Input.Devices);
    }

    [Fact]
    public void QueuedProviderActionsDoNotReachARemovedUser()
    {
        var user = Input.Input.AddUser();
        user.Pair(_provider.Device);
        _provider.Context.Events.WriteAction(user, Fire(user).Untyped, InputValue.FromButton(true));
        Input.Input.RemoveUser(user);
        Poll();
        Assert.False(Fire(Input.Input.PrimaryUser).IsActuated);
    }

    [Fact]
    public void AProviderWithTwoDevicesGetsOnePanelCallback()
    {
        _provider.Context.AddDevice(new(InputLayouts.Gamepad, "Another device"));
        Poll();
        Assert.False(Input.Input.PrimaryUser.OpenBindingPanel());
        Assert.Equal(1, _provider.Panels);
    }

    [Fact]
    public void RemovingTheSourceDeviceClearsItsActionsWhileAnotherProviderRemains()
    {
        var second = new OtherProvider(InputResolution.Actions);
        InputProviderRegistration.Register(() => second);
        var user = Input.Input.PrimaryUser;
        _provider.Context.Events.WriteAction(user, Fire(user).Untyped, InputValue.FromButton(true));
        Poll();
        Assert.True(Fire(user).IsActuated);
        _provider.WriteRaw = false;
        _provider.Context.RemoveDevice(_provider.Device);
        Poll();
        Assert.False(Fire(user).IsActuated);
    }

    [Fact]
    public void RemovedUserReportsNoActiveMaps()
    {
        var user = Input.Input.AddUser();
        user.Pair(_provider.Device);
        Poll();
        _provider.Reports.Clear();
        Input.Input.RemoveUser(user);
        Poll();
        Assert.Empty(Assert.Single(_provider.Reports, report => report.User == user).Maps);
    }

    [Fact]
    public void EndingPlayInAMapNotificationDropsTheRestOfTheGeneration()
    {
        var second = new OtherProvider(InputResolution.Actions);
        InputProviderRegistration.Register(() => second);
        Poll();
        second.Reports.Clear();
        _provider.OnMaps = (user, maps) =>
        {
            Assert.True(user.IsValid);
            InputProviderRuntime.DispatchMaps();
            InputSession.End();
        };
        Input.Input.PrimaryUser.PushContext(new InputActionMap(XxHash64.HashUtf8("Menu"), "Menu"));
        Poll();
        Assert.Empty(second.Reports);
    }

    [Fact]
    public void BackgroundCustomActionValuesUseTheDeclaredSchemaAndPassThroughEvents()
    {
        _world.LoadActions(
            """{"valueTypes":{"Marker":{"actuation":"none","fields":[{"name":"X","type":"Axis"}]}}"""
                + ""","maps":{"Gameplay":{"default":true,"actions":{"Marker":{"type":"Pass"""
                + """Through","value":"Marker"}}}}}"""
        );
        var user = Input.Input.PrimaryUser;
        ulong id = XxHash64.HashUtf8("Gameplay/Marker");
        ulong type = NativeMethods.acacia_input_action_value_type_id(user.Index, id);
        ulong schema = NativeMethods.acacia_input_action_value_schema_hash(user.Index, id);
        static bool Read(InputValue value, out InputValue result)
        {
            result = value;
            return value.Kind == InputValueKind.Custom;
        }
        var action = new InputAction<InputValue>(
            user,
            id,
            "Gameplay/Marker",
            InputValueType<InputValue>.Custom("Marker", type, schema, 4, Read)
        );
        var events = new List<InputValue>();
        void Performed(in InputActionContext<InputValue> context) => events.Add(context.Value);
        action.Performed += Performed;
        Exception? failure = null;
        var thread = new Thread(() =>
        {
            try
            {
                _provider.Context.Events.WriteAction(
                    user,
                    action.Untyped,
                    InputValue.FromCustom(type, schema, BitConverter.GetBytes(1f))
                );
            }
            catch (Exception error)
            {
                failure = error;
            }
        });
        thread.Start();
        thread.Join();
        Assert.Null(failure);
        Assert.Empty(events);
        Poll();
        Assert.True(Assert.Single(events).TryGetCustom(type, schema, out var data));
        Assert.Equal(1f, BitConverter.ToSingle(data.Span));
        Assert.False(action.IsActuated);
        Poll();
        Assert.Single(events);
        _provider.Context.Events.WriteAction(
            user,
            action.Untyped,
            InputValue.FromCustom(type, schema + 1, BitConverter.GetBytes(2f))
        );
        Assert.Throws<InvalidOperationException>(Poll);
        _provider.Context.Events.WriteAction(
            user,
            action.Untyped,
            InputValue.FromCustom(type, schema, BitConverter.GetBytes(2f))
        );
        Poll();
        Assert.Equal(2, events.Count);
        Assert.True(action.RawValue.TryGetCustom(type, schema, out data));
        Assert.Equal(2f, BitConverter.ToSingle(data.Span));
    }

    private class ActionProvider(InputResolution resolution = InputResolution.Actions) : InputDeviceProvider
    {
        internal InputProviderContext Context = null!;
        internal InputDevice Device;
        internal int Panels;
        internal bool WriteRaw = true;
        internal Action<InputUser, IReadOnlyList<InputActionMap>>? OnMaps;
        internal Func<InputUser, bool>? OnPanel;
        internal readonly List<(InputUser User, IReadOnlyList<InputActionMap> Maps)> Reports = new();
        protected internal override InputResolution Resolution => resolution;

        protected internal override void Start(InputProviderContext context)
        {
            Context = context;
            Device = context.AddDevice(new(InputLayouts.Gamepad, "Action provider"));
        }

        protected internal override void Poll()
        {
            if (WriteRaw)
                Context.Events.Write(Device, InputControlPath.Of(GamepadButton.South), true);
        }

        protected internal override void ActiveMapsChanged(InputUser user, IReadOnlyList<InputActionMap> maps)
        {
            Reports.Add((user, maps));
            OnMaps?.Invoke(user, maps);
        }

        protected internal override bool OpenBindingPanel(InputUser user)
        {
            Panels++;
            return OnPanel?.Invoke(user) ?? false;
        }
    }

    private sealed class OtherProvider(InputResolution resolution) : ActionProvider(resolution);
}
