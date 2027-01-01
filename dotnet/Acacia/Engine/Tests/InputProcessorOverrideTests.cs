using System.Numerics;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Shared;
using Xunit;

namespace Acacia.Engine.Tests;

/// Processor overrides set through action handles. Look is the left stick as a Vector2 that
/// normalizes; Turn is the right stick's X behind an authored dead zone of a half.
public sealed class InputProcessorOverrideTests : IDisposable
{
    private const string Actions =
        "{\"maps\":{\"Gameplay\":{\"default\":true,\"actions\":{"
        + "\"Look\":{\"type\":\"Vector2\",\"bindings\":"
        + "[{\"path\":\"Gamepad/LeftStick\",\"processors\":[\"Normalize\"]}]},"
        + "\"Turn\":{\"type\":\"Axis\",\"bindings\":"
        + "[{\"path\":\"Gamepad/RightStickX\",\"processors\":[\"Deadzone(0.5)\"]}]}}}}}";

    private const string Pad = "{\"id\":9,\"layout\":\"Gamepad\",\"name\":\"Pad\"}";

    private readonly NativeInputWorld _world = NativeInputWorld.Install();

    public InputProcessorOverrideTests()
    {
        _world.LoadActions(Actions);
        _world.DeviceFrame("{\"devices\":[" + Pad + "]}");
        Input.Input.PrimaryUser.Pair(Input.Input.Devices[0]);
    }

    public void Dispose() => _world.Dispose();

    private static InputAction<Vector2> Look =>
        new(Input.Input.PrimaryUser, XxHash64.HashUtf8("Gameplay/Look"), "Gameplay/Look", InputTypes.Vector2);

    private static InputAction<float> Turn =>
        new(Input.Input.PrimaryUser, XxHash64.HashUtf8("Gameplay/Turn"), "Gameplay/Turn", InputTypes.Axis);

    private void Sticks(string lookY, string turn) =>
        _world.DeviceFrame(
            "{\"devices\":["
                + Pad
                + "],\"events\":["
                + "{\"device\":9,\"path\":\"Gamepad/LeftStickX\",\"axis\":0},"
                + "{\"device\":9,\"path\":\"Gamepad/LeftStickY\",\"axis\":"
                + lookY
                + "},"
                + "{\"device\":9,\"path\":\"Gamepad/RightStickX\",\"axis\":"
                + turn
                + "}]}"
        );

    [Fact]
    public void OverridesApplyAfterTheAuthoredProcessorsFromTheNextFrame()
    {
        Assert.Equal(new InputProcessorOverrides(), Look.ProcessorOverrides);
        Assert.Equal(Vector2.One, new InputProcessorOverrides().Scale);
        Look.SetProcessorOverrides(new InputProcessorOverrides(new Vector2(0.5f, 0.25f), InvertY: true));
        Turn.SetProcessorOverrides(new InputProcessorOverrides(new Vector2(2, 8), InvertX: true, Deadzone: 0.25f));
        Sticks("0.5", "0.625");
        Assert.Equal(new Vector2(0, -0.25f), Look.Value);
        Assert.Equal(-1f, Turn.Value);
        Turn.SetProcessorOverrides(new InputProcessorOverrides());
        Sticks("0.5", "0.75");
        Assert.Equal(0.5f, Turn.Value);
    }

    [Fact]
    public void OverridesSaveAndLoadWithTheUsersBindings()
    {
        var user = Input.Input.PrimaryUser;
        var overrides = new InputProcessorOverrides(new Vector2(1.5f, 0.75f), InvertX: true, Deadzone: 0.125f);
        Look.SetProcessorOverrides(overrides);
        Assert.Equal(overrides, Look.ProcessorOverrides);
        var saved = user.Bindings.Save();
        Assert.Equal(1, saved.Count);
        Assert.Contains("[processors.\"Gameplay/Look\"]", saved.ToToml());
        Look.SetProcessorOverrides(new InputProcessorOverrides());
        Assert.Equal(0, user.Bindings.Save().Count);
        user.Bindings.Load(InputBindingOverrides.Parse(saved.ToToml()));
        Assert.Equal(overrides, Look.ProcessorOverrides);
    }

    [Fact]
    public void OverridesRefuseValuesOffTheirRangeAndUnknownActions()
    {
        Look.SetProcessorOverrides(default);
        Assert.Equal(new InputProcessorOverrides(), Look.ProcessorOverrides);
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Look.SetProcessorOverrides(new InputProcessorOverrides(new Vector2(1, float.NaN)))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => Look.SetProcessorOverrides(new() { Deadzone = 1f }));
        Assert.Throws<ArgumentOutOfRangeException>(() => Look.SetProcessorOverrides(new() { Deadzone = -0.25f }));
        Assert.Equal(new InputProcessorOverrides(), Look.ProcessorOverrides);
        var gone = new InputAction<float>(
            Input.Input.PrimaryUser,
            XxHash64.HashUtf8("Gameplay/Gone"),
            "Gameplay/Gone",
            InputTypes.Axis
        );
        Assert.Throws<BindingException>(() => _ = gone.ProcessorOverrides);
        Assert.Throws<BindingException>(() => gone.SetProcessorOverrides(new InputProcessorOverrides()));
        Assert.Throws<InvalidOperationException>(() => _ = default(InputAction<float>).ProcessorOverrides);
    }
}
