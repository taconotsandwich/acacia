namespace Acacia.Testing;

[AttributeUsage(AttributeTargets.Method)]
public sealed class AcaciaTestAttribute : Attribute
{
    public string Fixture { get; set; } = "";
    public TestHost Host { get; set; } = TestHost.App;
    public TestPresentation Presentation { get; set; } = TestPresentation.Headless;
    public string[] Requires { get; set; } = [];
    public string[] Tags { get; set; } = [];
    public double FrameDelta { get; set; } = 1.0 / 60.0;

    // Zero leaves the project's authored fixed timestep unchanged.
    public double FixedDelta { get; set; }
    public int MaxFrames { get; set; } = 600;
    public int TimeoutMilliseconds { get; set; } = 30_000;
}
