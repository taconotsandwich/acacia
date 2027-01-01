namespace Acacia.Engine.Audio;

public static partial class Audio
{
    /// <summary>
    /// Replace the target's curve and invalidate its prior handle. Gain and sends multiply their base levels; pan,
    /// transposition and effect parameters override their base values. Modulators combine afterward in slot order.
    /// Endpoint values are held.
    /// </summary>
    public static unsafe AudioAutomation ScheduleAutomation(
        AudioAutomationTarget target,
        ReadOnlySpan<AudioAutomationPoint> points
    )
    {
        ArgumentNullException.ThrowIfNull(target);
        FfiAudioAutomationTarget nativeTarget = target.ToNative();
        FfiAudioAutomationPoint[] native = target.Resolve(points);
        ulong id;
        fixed (FfiAudioAutomationPoint* pointer = native)
            AudioInterop.Check(
                NativeMethods.acacia_audio_automation_schedule(
                    (IntPtr)(&nativeTarget),
                    (IntPtr)pointer,
                    native.Length,
                    (IntPtr)(&id)
                ),
                "Automation scheduling failed"
            );
        return new AudioAutomation(target, id);
    }
}
