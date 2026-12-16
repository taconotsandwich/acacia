namespace Acacia.Engine.Tweening;

public static class TweenEffects
{
    public static TweenClip Shake<T>(
        TweenTarget<T> target,
        T amplitude,
        double durationSeconds,
        TweenShakeSettings settings
    )
        where T : unmanaged =>
        TweenClip.CreateEffect(
            target,
            amplitude,
            durationSeconds,
            new(0, settings.Frequency, settings.Damping, settings.Seed)
        );

    public static TweenClip Punch<T>(
        TweenTarget<T> target,
        T amplitude,
        double durationSeconds,
        TweenPunchSettings settings
    )
        where T : unmanaged =>
        TweenClip.CreateEffect(target, amplitude, durationSeconds, new(1, settings.Frequency, settings.Damping, null));
}
