namespace Acacia.Engine.Audio;

/// <summary>Fade duration and curve.</summary>
public readonly record struct AudioFade
{
    /// <summary>Fade duration in seconds.</summary>
    public float Seconds { get; init; }
    public CurveShape Shape { get; init; }

    public static AudioFade Immediate => default;

    public static AudioFade Linear(float seconds) => Create(seconds, CurveShape.Linear);

    public static AudioFade EaseIn(float seconds) => Create(seconds, CurveShape.EaseIn);

    public static AudioFade EaseOut(float seconds) => Create(seconds, CurveShape.EaseOut);

    public static AudioFade SCurve(float seconds) => Create(seconds, CurveShape.SCurve);

    private static AudioFade Create(float seconds, CurveShape shape)
    {
        AudioGuards.RequireFade(new AudioFade { Seconds = seconds, Shape = shape }, nameof(seconds));
        return new AudioFade { Seconds = seconds, Shape = shape };
    }
}
