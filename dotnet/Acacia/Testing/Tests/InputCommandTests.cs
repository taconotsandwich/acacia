using System.Text.Json;
using Acacia.Engine;
using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Testing.Tests;

public sealed class InputCommandTests
{
    [Fact]
    public void AWindowIsTargetedByItsId()
    {
        TestContext context = TestExecutionTests.Context();
        context.UI.Window(new Acacia.Engine.Window.WindowId(9)).Find("root").Key("Escape", true);
        Assert.Equal(9UL, context.DrainCommands().Single().GetProperty("target").GetProperty("window").GetUInt64());
    }

    [Fact]
    public void RawInputRetainsTheSelectedWindowWithoutScopingGamepads()
    {
        TestContext context = TestExecutionTests.Context();
        context.Input.Window = new Acacia.Engine.Window.WindowId(7);
        context.Input.Press(Key.Space);
        context.Input.Release(Key.Space);
        context.Input.TypeText("panel");
        context.Input.MovePointer(12, 34);
        context.Input.PressMouse(MouseButton.Left);
        context.Input.ReleaseMouse(MouseButton.Left);
        context.Input.Scroll(0, 2);
        Assert.All(context.DrainCommands(), command => Assert.Equal(7UL, command.GetProperty("window").GetUInt64()));
        context.Input.SetGamepadButton(0, 0, true);
        Assert.False(context.DrainCommands().Single().TryGetProperty("window", out _));
    }

    [Theory]
    [InlineData(MouseButton.Left, "LeftButton")]
    [InlineData(MouseButton.Right, "RightButton")]
    [InlineData(MouseButton.Middle, "MiddleButton")]
    [InlineData(MouseButton.Back, "Button4")]
    [InlineData(MouseButton.Forward, "Button5")]
    public void MouseCommandsUseTheRuntimeControlNames(MouseButton button, string control)
    {
        TestContext context = TestExecutionTests.Context();
        context.Input.PressMouse(button);
        context.Input.ReleaseMouse(button);
        JsonElement[] commands = context.DrainCommands().ToArray();
        Assert.Equal("press_mouse", commands[0].GetProperty("op").GetString());
        Assert.Equal("release_mouse", commands[1].GetProperty("op").GetString());
        Assert.All(commands, command => Assert.Equal(control, command.GetProperty("button").GetString()));
    }

    [Fact]
    public void KeyboardCommandsPreserveTheTypedControlAndOperation()
    {
        TestContext context = TestExecutionTests.Context();
        context.Input.Press(Key.Space);
        context.Input.Release(Key.Space);
        JsonElement[] commands = context.DrainCommands().ToArray();
        Assert.Equal("press", commands[0].GetProperty("op").GetString());
        Assert.Equal("release", commands[1].GetProperty("op").GetString());
        Assert.All(commands, command => Assert.Equal("Space", command.GetProperty("key").GetString()));
    }

    [Fact]
    public void GamepadCommandsPreserveDeviceIndicesAndSignedAxes()
    {
        TestContext context = TestExecutionTests.Context();
        context.Input.SetGamepadButton(3, 8, true);
        context.Input.SetGamepadAxis(3, 2, -0.75f);
        JsonElement[] commands = context.DrainCommands().ToArray();
        Assert.Equal("set_gamepad_button", commands[0].GetProperty("op").GetString());
        Assert.Equal(8U, commands[0].GetProperty("button").GetUInt32());
        Assert.True(commands[0].GetProperty("pressed").GetBoolean());
        Assert.Equal("set_gamepad_axis", commands[1].GetProperty("op").GetString());
        Assert.Equal(2U, commands[1].GetProperty("axis").GetUInt32());
        Assert.Equal(-0.75f, commands[1].GetProperty("value").GetSingle());
        Assert.All(commands, command => Assert.Equal(3U, command.GetProperty("device").GetUInt32()));
    }

    [Fact]
    public void PointerTextAndReleaseCommandsRemainOrdered()
    {
        TestContext context = TestExecutionTests.Context();
        context.Input.MovePointer(12.5f, 30);
        context.Input.Scroll(-2, 3);
        context.Input.TypeText("test\ntext");
        context.Input.ReleaseAll();
        JsonElement[] commands = context.DrainCommands().ToArray();
        Assert.Equal(
            ["move_pointer", "scroll", "type_text", "release_all"],
            commands.Select(command => command.GetProperty("op").GetString())
        );
        Assert.Equal(12.5f, commands[0].GetProperty("x").GetSingle());
        Assert.Equal(-2f, commands[1].GetProperty("x").GetSingle());
        Assert.Equal("test\ntext", commands[2].GetProperty("text").GetString());
        Assert.Single(commands[3].EnumerateObject());
    }

    [Fact]
    public void InvalidControlsAndNonFiniteValuesCannotReachTheHost()
    {
        TestContext context = TestExecutionTests.Context();
        Assert.Throws<ArgumentOutOfRangeException>(() => context.Input.Press((Key)byte.MaxValue));
        Assert.Throws<ArgumentOutOfRangeException>(() => context.Input.PressMouse((MouseButton)int.MaxValue));
        Assert.Throws<ArgumentOutOfRangeException>(() => context.Input.SetGamepadAxis(0, 0, float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => context.Input.SetGamepadAxis(0, 0, 1.01f));
        Assert.Throws<ArgumentException>(() => context.Input.MovePointer(float.PositiveInfinity, 0));
        Assert.Empty(context.DrainCommands());
    }
}
