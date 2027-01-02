using System.Numerics;
using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputDevicesTests
{
    [Fact]
    public void ControlPathRoundTripsThroughText()
    {
        using var world = NativeInputWorld.Install();
        Assert.True(InputControlPath.TryParse("Keyboard/Space", out var path));
        Assert.Equal("Keyboard/Space", path.ToString());
        Assert.Equal("Space", path.ControlName);
        Assert.Equal(InputLayouts.Keyboard, path.Layout);
        Assert.False(path.IsNone);
        Assert.True(InputControlPath.None.IsNone);
        Assert.False(InputControlPath.TryParse("Missing/Space", out _));
        Assert.False(InputControlPath.TryParse("Keyboard/Missing", out _));
    }

    [Fact]
    public void ControlPathFromOfEqualsTheParsedPath()
    {
        using var world = NativeInputWorld.Install();
        InputControlPath[] paths =
        [
            InputControlPath.Of(Key.KeyW),
            InputControlPath.Of(MouseButton.Back),
            InputControlPath.Of(GamepadButton.South),
            InputControlPath.Of(GamepadAxis.LeftTrigger),
            InputControlPath.Of(GamepadStick.Left),
            InputControlPath.MousePosition,
            InputControlPath.MouseDelta,
            InputControlPath.MouseScroll,
        ];
        foreach (var path in paths)
        {
            Assert.True(InputControlPath.TryParse(path.ToString(), out var parsed));
            Assert.Equal(path, parsed);
            Assert.True(path == parsed);
            Assert.Equal(path.GetHashCode(), parsed.GetHashCode());
        }
        Assert.Throws<ArgumentOutOfRangeException>(() => InputControlPath.Of((Key)byte.MaxValue));
    }

    [Fact]
    public void DeviceWhoseLayoutExtendsGamepadIsAGamepad()
    {
        using var world = NativeInputWorld.Install();
        world.DeviceFrame("""{"devices":[{"id":7,"layout":"TestPad","name":"Studio pad"}]}""");
        var device = Assert.Single(Input.Input.Devices);
        Assert.Equal(new InputDeviceId(7), device.Id);
        Assert.Equal("TestPad", device.Layout.Name);
        Assert.Equal(InputLayouts.Gamepad, device.Layout.Base);
        Assert.True(device.Is(InputLayouts.Gamepad));
        Assert.True(GamepadDevice.TryOf(device, out var pad));
        Assert.Equal(device, pad.Device);
        var south = Assert.Single(device.Controls, control => control.Name == "South");
        Assert.Equal(InputControlPath.Of(GamepadButton.South), south.Path);
        Assert.Contains(InputUsages.Submit, south.Usages);
        Assert.True(InputUsage.TryParse("Submit", out var submit));
        Assert.Equal(InputUsages.Submit, submit);
        Assert.False(InputUsage.TryParse("Unknown", out _));
        Assert.False(device.TryGetUser(out _));
    }

    [Fact]
    public void GamepadDeviceReadsTheRightPadAfterAReplug()
    {
        using var world = NativeInputWorld.Install();
        world.DeviceFrame(
            """
            {"devices":[{"id":107,"layout":"Gamepad","name":"First"},{"id":309,"layout":"Gamepad","name":"Second"}],
             "events":[{"device":309,"path":"Gamepad/South","button":true},
                       {"device":309,"path":"Gamepad/LeftStickX","axis":0.75}]}
            """
        );
        Assert.True(GamepadDevice.TryOf(Input.Input.Devices[1], out var second));
        Assert.True(second.IsPressed(GamepadButton.South));
        Assert.True(second.StartedThisFrame(GamepadButton.South));
        Assert.Equal(new Vector2(0.75f, 0), second.Stick(GamepadStick.Left));
        world.DeviceFrame("""{"devices":[{"id":309,"layout":"Gamepad","name":"Second"}]}""");
        Assert.True(second.IsPressed(GamepadButton.South));
        world.DeviceFrame("""{"devices":[]}""");
        Assert.False(second.IsConnected);
        Assert.False(second.IsPressed(GamepadButton.South));
        world.DeviceFrame(
            """
            {"devices":[{"id":805,"layout":"Gamepad","name":"Replacement"},
                        {"id":309,"layout":"Gamepad","name":"Second"}],
             "events":[{"device":805,"path":"Gamepad/South","button":true},
                       {"device":309,"path":"Gamepad/East","button":true}]}
            """
        );
        Assert.True(second.IsConnected);
        Assert.False(second.IsPressed(GamepadButton.South));
        Assert.True(second.IsPressed(GamepadButton.East));
    }

    [Fact]
    public void ProviderControlsKeepTheirTypeAndPerDeviceEdges()
    {
        using var world = NativeInputWorld.Install();
        const string devices =
            """[{"id":7,"layout":"TestPad","name":"First"},{"id":9,"layout":"TestPad","name":"Second"}]""";
        world.DeviceFrame("{\"devices\":" + devices + "}");
        var left = Assert.Single(Input.Input.Devices[0].Controls, control => control.Name == "TouchpadPress");
        var right = Assert.Single(Input.Input.Devices[1].Controls, control => control.Name == "TouchpadPress");
        var position = Assert.Single(Input.Input.Devices[0].Controls, control => control.Name == "Touchpad");
        var trigger = Assert.Single(Input.Input.Devices[0].Controls, control => control.Name == "Trigger");
        Assert.Equal(InputValueKind.Button, left.Value.Kind);
        Assert.False(left.Value.Button);
        Assert.Equal(Vector2.Zero, position.Value.Vector2);
        Assert.Equal(0f, trigger.Value.Axis);
        Assert.Contains(InputUsages.Menu, left.Usages);
        Assert.DoesNotContain(
            InputUsages.Menu,
            Assert.Single(Input.Input.Devices[0].Controls, control => control.Name == "Start").Usages
        );
        world.DeviceFrame(
            "{\"devices\":"
                + devices
                + """, "events":[{"device":7,"path":"TestPad/TouchpadPress","button":true},"""
                + """{"device":7,"path":"TestPad/Touchpad","vector2":[0.2,0.3]}]}"""
        );
        Assert.True(left.StartedThisFrame);
        Assert.True(left.IsActuated);
        Assert.False(right.IsActuated);
        Assert.False(right.StartedThisFrame);
        Assert.Equal(new Vector2(0.2f, 0.3f), position.Value.Vector2);
        world.DeviceFrame(
            "{\"devices\":" + devices + """, "events":[{"device":7,"path":"TestPad/TouchpadPress","button":false}]}"""
        );
        Assert.True(left.CanceledThisFrame);
        Assert.False(left.StartedThisFrame);
        world.DeviceFrame("{\"devices\":" + devices + "}");
        Assert.False(left.CanceledThisFrame);
        world.DeviceFrame("""{"devices":[]}""");
        Assert.False(left.Value.Button);
        Assert.Equal(Vector2.Zero, position.Value.Vector2);
    }
}
