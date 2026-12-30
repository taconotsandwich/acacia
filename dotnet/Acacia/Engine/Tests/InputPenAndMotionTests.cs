using System.Numerics;
using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputPenAndMotionTests : IDisposable
{
    private readonly NativeInputWorld _world = NativeInputWorld.Install();

    public void Dispose() => _world.Dispose();

    private static InputDevice DeviceOf(uint id) =>
        Assert.Single(Input.Input.Devices, device => device.Id == new InputDeviceId(id));

    [Fact]
    public void PenReadsItsTipBarrelTiltTwistAndHover()
    {
        _world.DeviceFrame(
            """
            {"devices":[{"id":30,"layout":"Pen","name":"Stylus"},{"id":31,"layout":"Gamepad","name":"Pad"}],
             "events":[{"device":30,"path":"Pen/Position","vector2":[40,30]},
                       {"device":30,"path":"Pen/Tip","button":true},
                       {"device":30,"path":"Pen/Pressure","axis":0.5},
                       {"device":30,"path":"Pen/Tilt","vector2":[0.25,-0.5]},
                       {"device":30,"path":"Pen/Twist","axis":0.75},
                       {"device":30,"path":"Pen/FirstBarrel","button":true}]}
            """
        );
        Assert.False(PenDevice.TryOf(DeviceOf(31), out _));
        Assert.True(PenDevice.TryOf(DeviceOf(30), out var pen));
        Assert.True(pen.Device.Is(InputLayouts.Pen));
        Assert.Equal("Stylus", pen.Name);
        Assert.True(pen.IsConnected);
        Assert.Equal(new Vector2(40, 30), pen.Position);
        Assert.Equal(0.5f, pen.Pressure);
        Assert.Equal(new Vector2(0.25f, -0.5f), pen.Tilt);
        Assert.Equal(0.75f, pen.Twist);
        Assert.True(pen.IsPressed(PenButton.Tip));
        Assert.True(pen.StartedThisFrame(PenButton.Tip));
        Assert.True(pen.IsPressed(PenButton.FirstBarrel));
        Assert.False(pen.IsPressed(PenButton.SecondBarrel));
        Assert.False(pen.IsPressed(PenButton.Eraser));
        Assert.False(pen.IsHovering);

        _world.DeviceFrame(
            """
            {"devices":[{"id":30,"layout":"Pen","name":"Stylus"}],
             "events":[{"device":30,"path":"Pen/Tip","button":false},
                       {"device":30,"path":"Pen/Hover","button":true}]}
            """
        );
        Assert.True(pen.CanceledThisFrame(PenButton.Tip));
        Assert.False(pen.IsPressed(PenButton.Tip));
        Assert.True(pen.IsHovering);
    }

    [Fact]
    public void PenButtonPathsAreThePenLayoutsControls()
    {
        foreach (PenButton button in Enum.GetValues<PenButton>())
        {
            var path = InputControlPath.Of(button);
            Assert.Equal(InputLayouts.Pen, path.Layout);
            Assert.Equal(button.ToString(), path.ControlName);
        }
        Assert.Throws<ArgumentOutOfRangeException>(() => InputControlPath.Of((PenButton)99));
    }

    [Fact]
    public void EachMotionSensorReadsItsOwnLayout()
    {
        _world.DeviceFrame(
            """
            {"devices":[{"id":40,"layout":"Gyroscope","name":"Gyro"},
                        {"id":41,"layout":"Accelerometer","name":"Accel"},
                        {"id":42,"layout":"AttitudeSensor","name":"Attitude"}],
             "events":[{"device":40,"path":"Gyroscope/AngularVelocity","vector3":[0.5,-1,2]},
                       {"device":41,"path":"Accelerometer/Acceleration","vector3":[0,-9.75,0.25]},
                       {"device":42,"path":"AttitudeSensor/Attitude","quaternion":[0,0.6,0,0.8]}]}
            """
        );
        Assert.True(GyroscopeDevice.TryOf(DeviceOf(40), out var gyroscope));
        Assert.Equal(new Vector3(0.5f, -1, 2), gyroscope.AngularVelocity);
        Assert.Equal("Gyro", gyroscope.Name);
        Assert.True(gyroscope.IsConnected);
        Assert.True(AccelerometerDevice.TryOf(DeviceOf(41), out var accelerometer));
        Assert.Equal(new Vector3(0, -9.75f, 0.25f), accelerometer.Acceleration);
        Assert.Equal("Accel", accelerometer.Name);
        Assert.True(AttitudeSensorDevice.TryOf(DeviceOf(42), out var attitude));
        Assert.Equal(new Quaternion(0, 0.6f, 0, 0.8f), attitude.Attitude);
        Assert.Equal(DeviceOf(42), attitude.Device);

        Assert.False(GyroscopeDevice.TryOf(DeviceOf(41), out _));
        Assert.False(AccelerometerDevice.TryOf(DeviceOf(42), out _));
        Assert.False(AttitudeSensorDevice.TryOf(DeviceOf(40), out _));

        _world.DeviceFrame(
            """
            {"devices":[{"id":40,"layout":"Gyroscope","name":"Gyro"},
                        {"id":42,"layout":"AttitudeSensor","name":"Attitude"}]}
            """
        );
        Assert.Equal(new Vector3(0.5f, -1, 2), gyroscope.AngularVelocity);
        _world.DeviceFrame("""{"devices":[]}""");
        Assert.False(gyroscope.IsConnected);
        Assert.Equal(Vector3.Zero, gyroscope.AngularVelocity);
        Assert.Equal(Quaternion.Identity, attitude.Attitude);
    }

    [Fact]
    public void MotionSensorsStartDisabledAndReportDeniedWithoutProviderSupport()
    {
        Assert.False(Input.Input.MotionSensorsEnabled);
        Assert.Equal(MotionSensorPermission.Denied, Input.Input.MotionSensorPermission);

        Input.Input.MotionSensorsEnabled = true;
        Assert.True(Input.Input.MotionSensorsEnabled);
        Assert.Equal(MotionSensorPermission.Denied, Input.Input.MotionSensorPermission);

        Input.Input.MotionSensorsEnabled = false;
        Assert.False(Input.Input.MotionSensorsEnabled);
    }
}
