namespace Acacia.Engine.Tests;

/// <summary>
/// A script that reads the clock in <c>Awake</c> and <c>OnEnable</c>, and sets the time scale
/// in <c>OnEnable</c>.
/// </summary>
internal sealed partial class ScriptHarnessClockScript : AcaciaScript, IAwake, IOnEnable
{
    /// <summary>The time scale <c>OnEnable</c> sets.</summary>
    internal const float ScaleSetInOnEnable = 0.5f;

    internal ulong AwakeFrameCount { get; private set; }

    internal double AwakeElapsedTime { get; private set; }

    internal float AwakeUnscaledDeltaTime { get; private set; }

    internal ulong OnEnableFrameCount { get; private set; }

    internal double OnEnableElapsedTime { get; private set; }

    internal float OnEnableScaleBeforeSet { get; private set; }

    internal float OnEnableScaleAfterSet { get; private set; }

    public void Awake()
    {
        AwakeFrameCount = Time.FrameCount;
        AwakeElapsedTime = Time.ElapsedTime;
        AwakeUnscaledDeltaTime = Time.UnscaledDeltaTime;
    }

    public void OnEnable()
    {
        OnEnableFrameCount = Time.FrameCount;
        OnEnableElapsedTime = Time.ElapsedTime;
        OnEnableScaleBeforeSet = Time.TimeScale;
        Time.TimeScale = ScaleSetInOnEnable;
        OnEnableScaleAfterSet = Time.TimeScale;
    }
}
