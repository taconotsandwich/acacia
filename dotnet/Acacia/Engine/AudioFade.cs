namespace Acacia.Engine;

/// <summary>Fade duration and curve.</summary>
public readonly record struct AudioFade
{
    /// <summary>Fade duration in seconds.</summary>
    public float Seconds { get; init; }
    public FadeShape Shape { get; init; }

    public static AudioFade Immediate => default;

    public static AudioFade Linear(float seconds) => Create(seconds, FadeShape.Linear);
    public static AudioFade EaseIn(float seconds) => Create(seconds, FadeShape.EaseIn);
    public static AudioFade EaseOut(float seconds) => Create(seconds, FadeShape.EaseOut);
    public static AudioFade SCurve(float seconds) => Create(seconds, FadeShape.SCurve);

    private static AudioFade Create(float seconds, FadeShape shape)
    {
        AudioGuards.RequireFade(new AudioFade { Seconds = seconds, Shape = shape }, nameof(seconds));
        return new AudioFade
        {
            Seconds = seconds,
            Shape = shape,
        };
    }
}
