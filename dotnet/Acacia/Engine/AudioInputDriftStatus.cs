namespace Acacia.Engine;

public readonly record struct AudioInputDriftStatus(
    float CorrectionPpm,
    uint BufferedFrames,
    uint TargetFrames,
    bool Limited
);
