namespace Acacia.Engine;

public readonly partial struct InputUser
{
    public void Rumble(float lowFrequency, float highFrequency, TimeSpan duration)
    {
        int user = RequireIndex();
        if (!float.IsFinite(lowFrequency) || lowFrequency is < 0 or > 1)
            throw new ArgumentOutOfRangeException(nameof(lowFrequency));
        if (!float.IsFinite(highFrequency) || highFrequency is < 0 or > 1)
            throw new ArgumentOutOfRangeException(nameof(highFrequency));
        if (duration < TimeSpan.Zero)
            throw new ArgumentOutOfRangeException(nameof(duration));
        StatusCode status = NativeMethods.acacia_input_user_rumble(
            user,
            lowFrequency,
            highFrequency,
            duration.TotalSeconds
        );
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input rumble failed", status));
    }

    public void StopRumble()
    {
        StatusCode status = NativeMethods.acacia_input_user_stop_rumble(RequireIndex());
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input rumble stop failed", status));
    }
}
