namespace Acacia.Engine.Audio;

/// <summary>The last render block's correction and queue depth, at the device rate.</summary>
/// <param name="CorrectionPpm">The resampling correction, in parts per million.</param>
/// <param name="BufferedFrames">The frames queued between the input and the monitor.</param>
/// <param name="TargetFrames">The queue depth the correction aims for.</param>
/// <param name="Limited">
/// The correction reached its configured bound; the clock mismatch or queue disturbance can exceed what this
/// configuration can follow.
/// </param>
public readonly record struct AudioInputDriftStatus(
    float CorrectionPpm,
    uint BufferedFrames,
    uint TargetFrames,
    bool Limited
);
