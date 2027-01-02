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

    /// <summary>The seconds the clock moves each frame.</summary>
    public float FrameDelta { get; set; } = 1f / 60f;

    /// <summary>The seconds of one fixed tick. Zero, the default, keeps the project's own.</summary>
    public float FixedDelta { get; set; }

    public int MaxFrames { get; set; } = 600;
    public int TimeoutMilliseconds { get; set; } = 30_000;

    /// <summary>How many games the test may have started and not stopped at one time.</summary>
    public int MaxInstances { get; set; } = 8;
}
