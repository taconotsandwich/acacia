namespace Acacia.Engine;

public readonly record struct AudioInputDriftOptions
{
    public AudioInputDriftOptions() { }

    public float MaxCorrectionPpm { get; init; } = 1000f;
    public float ResponseSeconds { get; init; } = 2f;
}
