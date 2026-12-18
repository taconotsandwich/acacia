using Acacia.Engine;
using Acacia.Engine.Cameras3D;
using Acacia.Testing;
using System.Numerics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using EngineClock = Acacia.Engine.Acacia;

public sealed class ManagedCaptureCase
{
    private Camera3D camera = null!;

    public ManagedCaptureCase()
    {
        QualificationMarkers.Write("fixture-ran.txt", "constructed");
    }

    [BeforeEach]
    public async Task Setup(TestContext test)
    {
        camera = test.Fixture.Node("Camera").Require<Camera3D>();
        Expect.Equal(CameraClearMode.SolidColor, camera.ClearMode);
        Expect.Equal(new Vector4(0, 0, 1, 1), camera.ClearColor);
        await EngineClock.NextFrame();
        await EngineClock.NextFrame();
        Expect.IsTrue(GameplayCounter.Updates > 0, "Packed gameplay must run beside the camera test.");
    }

    [AcaciaTest(Fixture = "assets/worlds/counter.acacia", Host = TestHost.Player,
        Presentation = TestPresentation.Offscreen, MaxFrames = 30,
        TimeoutMilliseconds = 120000, Tags = new[] { "managed", "web", "gpu" })]
    [Covers("rendering.camera.clear_color")]
    [Covers("testing.capture_frame")]
    public async Task CapturesLiveCameraChanges(TestContext test)
    {
        camera.ClearColor = new Vector4(1, 0, 0, 1);
        await EngineClock.NextFrame();
        test.Snapshots.CaptureFrame("red");
        test.Observe("red_frame", test.Frame);
        await EngineClock.NextFrame();

        camera.ClearColor = new Vector4(0, 1, 0, 1);
        await EngineClock.NextFrame();
        test.Snapshots.CaptureFrame("green");
        test.Observe("green_frame", test.Frame);
        test.Observe("gameplay_updates", GameplayCounter.Updates);
        await EngineClock.NextFrame();
    }

    [AfterEach]
    public async Task Teardown(TestContext test)
    {
        await EngineClock.NextFrame();
        test.Observe("capture_teardown_completed", true);
    }
}
