namespace Acacia.Testing;

[AttributeUsage(AttributeTargets.Method)]
public sealed class AcaciaTestAttribute : Attribute
{
    public string Fixture { get; set; } = "";
    public TestHost Host { get; set; } = TestHost.App;

    /// <summary>
    /// The play plan of <c>*.acaprj</c> whose other games run beside the test. Set together with
    /// <see cref="Instance"/>.
    /// </summary>
    public string Plan { get; set; } = "";

    /// <summary>The instance of <see cref="Plan"/> the test takes the place of.</summary>
    public string Instance { get; set; } = "";
    public TestPresentation Presentation { get; set; } = TestPresentation.Headless;
    public string[] Requires { get; set; } = [];
    public string[] Tags { get; set; } = [];
    public double FrameDelta { get; set; } = 1.0 / 60.0;

    // Zero leaves the project's authored fixed timestep unchanged.
    public double FixedDelta { get; set; }
    public int MaxFrames { get; set; } = 600;
    public int TimeoutMilliseconds { get; set; } = 30_000;

    /// <summary>How many games the test may have started and not stopped at one time.</summary>
    public int MaxInstances { get; set; } = 8;
}
