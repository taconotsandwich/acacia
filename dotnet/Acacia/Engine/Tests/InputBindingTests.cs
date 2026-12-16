using Acacia.Engine.CompilerServices;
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
        new(Input.PrimaryUser, XxHash64.HashUtf8("Gameplay/" + name), "Gameplay/" + name, InputTypes.Button);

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
        Input.PrimaryUser.RebindFinished += Finish;
        var rebind = slot.StartRebind();
        Assert.Equal(InputRebindStatus.Listening, rebind.Status);
        Keys("""[{"device":7,"path":"Keyboard/Enter","button":true}]""");
        InputRebindDispatcher.DrainAndDispatch();
        InputRebindDispatcher.DrainAndDispatch();
        Assert.Equal(InputRebindStatus.Completed, Assert.Single(finished).Status);
        Assert.Equal(InputControlPath.Of(Key.Enter), rebind.Candidate);
        Assert.False(action.IsActuated);
        var saved = Input.PrimaryUser.Bindings.Save();
        Assert.Equal(1, saved.Count);
        Input.PrimaryUser.Bindings.ResetAll();
        Assert.Equal(InputControlPath.Of(Key.Space), slot.Path);
        Input.PrimaryUser.Bindings.Load(InputBindingOverrides.Parse(saved.ToToml()));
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
        Assert.Contains("Gameplay/Jump@#primary", Input.PrimaryUser.Bindings.Save().ToToml());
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
        Assert.Equal("Cross", Input.Devices[0].DisplayName(slot.Path));
        Assert.Null(slot.Glyph);
        _world.DeviceFrame("""{"devices":[]}""");
        Assert.Equal("South", slot.DisplayName);
    }

    [Fact]
    public void KeySlotDisplayNameFollowsTheInstalledLabels()
    {
        Keys();
        Assert.Equal("Z", Action("Forward").Binding(ControlScheme.None).DisplayName);
        Assert.Equal("Z", global::Acacia.Engine.Keyboard.Current.DisplayName(Key.KeyW));
        _world.DeviceFrame("""{"devices":[]}""");
        Assert.Equal("KeyW", Action("Forward").Binding(ControlScheme.None).DisplayName);
    }
}
