namespace Acacia.Engine;

internal readonly record struct AudioInputDriftStatus(
    float CorrectionPpm,
    uint BufferedFrames,
    uint TargetFrames,
    bool Limited
);
