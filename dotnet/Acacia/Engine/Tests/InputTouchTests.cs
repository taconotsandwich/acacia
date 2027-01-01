using System.Numerics;
using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputTouchTests : IDisposable
{
    private readonly NativeInputWorld _world = NativeInputWorld.Install();

    public void Dispose() => _world.Dispose();

    private void Frame(string events = "[]") =>
        _world.DeviceFrame(
            "{\"devices\":[{\"id\":17,\"layout\":\"TouchScreen\",\"name\":\"Screen\"}],\"events\":" + events + "}"
        );

    [Fact]
    public void PrimaryTouchIsTheFirstActiveFinger()
    {
        Assert.False(Touchscreen.Current.IsAvailable);
        Assert.False(Touchscreen.Current.TryGetPrimary(out _));
        Frame(
            """[{"device":17,"path":"TouchScreen/Finger3/Position","vector2":[10,20]},"""
                + """{"device":17,"path":"TouchScreen/Finger3/Phase","axis":1},"""
                + """{"device":17,"path":"TouchScreen/Finger0/Position","vector2":[90,80]},"""
                + """{"device":17,"path":"TouchScreen/Finger0/Phase","axis":4}]"""
        );
        Assert.True(Touchscreen.Current.IsAvailable);
        Assert.Equal(new InputDeviceId(17), Touchscreen.Current.Device.Id);
        Assert.Equal(1, Touchscreen.Current.TouchCount);
        Assert.True(Touchscreen.Current.TryGetPrimary(out var touch));
        Assert.Equal(new PointerId(4), touch.FingerId);
        Assert.Equal(TouchPhase.Began, touch.Phase);
        Assert.Equal(new Vector2(10, 20), touch.Position);
        Assert.Equal(touch, Touchscreen.Current.GetTouch(0));
        Assert.Throws<ArgumentOutOfRangeException>(() => Touchscreen.Current.GetTouch(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() => Touchscreen.Current.GetTouch(1));
        Frame("""[{"device":17,"path":"TouchScreen/Finger3/Phase","axis":5}]""");
        Assert.Equal(0, Touchscreen.Current.TouchCount);
        Assert.False(Touchscreen.Current.TryGetPrimary(out _));
    }

    [Fact]
    public void TouchesStayInContactOrderAndExposeMotionAndShape()
    {
        Frame("""[{"device":17,"path":"TouchScreen/Finger3/Phase","axis":1}]""");
        Frame(
            """[{"device":17,"path":"TouchScreen/Finger0/Phase","axis":1},"""
                + """{"device":17,"path":"TouchScreen/Finger3/Position","vector2":[12,23]},"""
                + """{"device":17,"path":"TouchScreen/Finger3/Delta","vector2":[2,3]},"""
                + """{"device":17,"path":"TouchScreen/Finger3/Pressure","axis":0.5},"""
                + """{"device":17,"path":"TouchScreen/Finger3/Radius","axis":4},"""
                + """{"device":17,"path":"TouchScreen/Finger3/Phase","axis":2}]"""
        );
        Assert.Equal(2, Touchscreen.Current.TouchCount);
        var first = Touchscreen.Current.GetTouch(0);
        Assert.Equal(new PointerId(4), first.FingerId);
        Assert.Equal(new PointerId(1), Touchscreen.Current.GetTouch(1).FingerId);
        Assert.Equal(TouchPhase.Moved, first.Phase);
        Assert.Equal(new Vector2(2, 3), first.Delta);
        Assert.Equal(0.5f, first.Pressure);
        Assert.Equal(4, first.Radius);
        Frame();
        Assert.Equal(TouchPhase.Stationary, Touchscreen.Current.GetTouch(0).Phase);
        Assert.Equal(Vector2.Zero, Touchscreen.Current.GetTouch(0).Delta);
        Frame("""[{"device":17,"path":"TouchScreen/Finger3/Phase","axis":4}]""");
        Frame("""[{"device":17,"path":"TouchScreen/Finger3/Phase","axis":1}]""");
        Assert.Equal(new PointerId(1), Touchscreen.Current.GetTouch(0).FingerId);
        Assert.Equal(new PointerId(4), Touchscreen.Current.GetTouch(1).FingerId);
    }

    [Fact]
    public void TouchReadsAllocateNothingAndDisappearWithTheDevice()
    {
        Frame("""[{"device":17,"path":"TouchScreen/Finger0/Phase","axis":1}]""");
        for (int i = 0; i < 10; i++)
            Read();
        long before = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 100; i++)
            Read();
        Assert.Equal(0, GC.GetAllocatedBytesForCurrentThread() - before);
        _world.DeviceFrame("""{"devices":[]}""");
        Assert.False(Touchscreen.Current.IsAvailable);
        Assert.Equal(0, Touchscreen.Current.TouchCount);
        Assert.False(Touchscreen.Current.TryGetPrimary(out _));

        static void Read()
        {
            _ = Touchscreen.Current.IsAvailable;
            _ = Touchscreen.Current.TouchCount;
            _ = Touchscreen.Current.TryGetPrimary(out _);
            _ = Touchscreen.Current.GetTouch(0);
        }
    }

    [Fact]
    public void CurrentTouchStateBelongsToTheReportedDevice()
    {
        _world.DeviceFrame(
            """{"devices":[{"id":17,"layout":"TouchScreen","name":"First"},"""
                + """{"id":18,"layout":"TouchScreen","name":"Second"}]"""
                + ""","events":[{"device":17,"path":"TouchScreen/Finger0/Position","vector2":[1,2]},"""
                + """{"device":17,"path":"TouchScreen/Finger0/Phase","axis":1},"""
                + """{"device":18,"path":"TouchScreen/Finger0/Position","vector2":[9,8]},"""
                + """{"device":18,"path":"TouchScreen/Finger0/Phase","axis":1}]}"""
        );
        Assert.Equal(new InputDeviceId(17), Touchscreen.Current.Device.Id);
        Assert.Equal(new Vector2(1, 2), Touchscreen.Current.GetTouch(0).Position);
        _world.DeviceFrame("""{"devices":[{"id":18,"layout":"TouchScreen","name":"Second"}]}""");
        Assert.Equal(new InputDeviceId(18), Touchscreen.Current.Device.Id);
        Assert.Equal(new Vector2(9, 8), Touchscreen.Current.GetTouch(0).Position);
    }
}
