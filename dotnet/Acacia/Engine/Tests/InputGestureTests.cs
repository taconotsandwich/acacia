using System.Numerics;
using Acacia.Engine.Input;
using Acacia.Engine.Window;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputGestureTests : IDisposable
{
    private readonly NativeInputWorld _world = NativeInputWorld.Install();

    public void Dispose() => _world.Dispose();

    [Fact]
    public void EmptyWorldReportsZeroPanAndPinchGesturesAndAllocatesNothing()
    {
        Span<PanGesture> pans = stackalloc PanGesture[4];
        Span<PinchGesture> pinches = stackalloc PinchGesture[4];

        Assert.Equal(0, Input.Input.ReadPanGestures(Span<PanGesture>.Empty));
        Assert.Equal(0, Input.Input.ReadPanGestures(pans));
        Assert.Equal(0, Input.Input.ReadPanGestures(pans, window: new WindowId(7)));
        Assert.Equal(0, Input.Input.ReadPinchGestures(Span<PinchGesture>.Empty));
        Assert.Equal(0, Input.Input.ReadPinchGestures(pinches));
        Assert.Equal(0, Input.Input.ReadPinchGestures(pinches, window: new WindowId(7)));

        for (int i = 0; i < 10; i++)
        {
            _ = Input.Input.ReadPanGestures(pans);
            _ = Input.Input.ReadPinchGestures(pinches);
        }
        long before = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 100; i++)
        {
            _ = Input.Input.ReadPanGestures(pans);
            _ = Input.Input.ReadPinchGestures(pinches);
        }
        Assert.Equal(0, GC.GetAllocatedBytesForCurrentThread() - before);
    }

    [Fact]
    public void GestureRecordsPreserveFieldsAndValueEquality()
    {
        var pan = new PanGesture(GesturePhase.Updated, new PointerId(42), new Vector2(10f, 20f), new Vector2(3f, -4f));
        Assert.Equal(GesturePhase.Updated, pan.Phase);
        Assert.Equal(new PointerId(42), pan.Pointer);
        Assert.Equal(new Vector2(10f, 20f), pan.Position);
        Assert.Equal(new Vector2(3f, -4f), pan.Delta);
        Assert.Equal(
            pan,
            new PanGesture(GesturePhase.Updated, new PointerId(42), new Vector2(10f, 20f), new Vector2(3f, -4f))
        );

        var pinch = new PinchGesture(
            GesturePhase.Started,
            new PointerId(1),
            new PointerId(2),
            new Vector2(50f, 60f),
            1.5f,
            0.25f
        );
        Assert.Equal(GesturePhase.Started, pinch.Phase);
        Assert.Equal(new PointerId(1), pinch.FirstPointer);
        Assert.Equal(new PointerId(2), pinch.SecondPointer);
        Assert.Equal(new Vector2(50f, 60f), pinch.Center);
        Assert.Equal(1.5f, pinch.Scale);
        Assert.Equal(0.25f, pinch.RotationRadians);
        Assert.Equal(
            pinch,
            new PinchGesture(
                GesturePhase.Started,
                new PointerId(1),
                new PointerId(2),
                new Vector2(50f, 60f),
                1.5f,
                0.25f
            )
        );
    }
}
