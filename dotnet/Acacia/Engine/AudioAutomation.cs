namespace Acacia.Engine;

/// <summary>A value at an absolute DSP sample; the automation target defines its meaning. Shape controls the transition to the following point.</summary>
public readonly record struct AudioAutomationPoint(ulong DspSample, float Value, FadeShape Shape = FadeShape.Linear)
{
    internal FfiAudioAutomationPoint ToNative()
    {
        RuntimeReferenceGuards.RequireFinite(Value, nameof(Value));
        if (!Enum.IsDefined(Shape)) throw new ArgumentOutOfRangeException(nameof(Shape));
        return new FfiAudioAutomationPoint { DspSample = DspSample, Value = Value, Shape = (byte)Shape };
    }
}

public enum AudioAutomationTargetKind : byte { VoiceGain, VoicePan, BusGain }

public readonly record struct AudioAutomationTarget
{
    private AudioAutomationTarget(AudioAutomationTargetKind kind, uint owner) { Kind = kind; OwnerId = owner; }
    public AudioAutomationTargetKind Kind { get; }
    internal uint OwnerId { get; }
    public static AudioAutomationTarget VoiceGain(AudioVoice voice) => new(AudioAutomationTargetKind.VoiceGain, voice.Id.NativeValue);
    public static AudioAutomationTarget VoicePan(AudioVoice voice) => new(AudioAutomationTargetKind.VoicePan, voice.Id.NativeValue);
    public static AudioAutomationTarget BusGain(AudioBus bus)
    {
        ArgumentNullException.ThrowIfNull(bus);
        return new(AudioAutomationTargetKind.BusGain, bus.Id.Value);
    }

    internal FfiAudioAutomationPoint Resolve(AudioAutomationPoint point)
    {
        FfiAudioAutomationPoint native = point.ToNative();
        if (Kind == AudioAutomationTargetKind.VoicePan)
        {
            ArgumentOutOfRangeException.ThrowIfLessThan(point.Value, -1);
            ArgumentOutOfRangeException.ThrowIfGreaterThan(point.Value, 1);
        }
        else AudioGuards.RequireNonNegative(point.Value, nameof(point.Value));
        return native;
    }

    internal FfiAudioAutomationPoint[] Resolve(ReadOnlySpan<AudioAutomationPoint> points)
    {
        ArgumentOutOfRangeException.ThrowIfGreaterThan(points.Length, AudioAutomation.MaxPoints);
        var native = new FfiAudioAutomationPoint[points.Length];
        for (int i = 0; i < points.Length; i++)
        {
            native[i] = Resolve(points[i]);
            if (i > 0 && points[i].DspSample <= points[i - 1].DspSample)
                throw new ArgumentException("Automation points must have strictly increasing samples", nameof(points));
        }
        return native;
    }
}

/// <summary>An accepted DSP clock curve. Edits preserve identity; cancellation or a new schedule on the target invalidates it.</summary>
public readonly record struct AudioAutomation
{
    internal const int MaxPoints = 4096;
    private readonly ulong _id;
    internal AudioAutomation(AudioAutomationTarget target, ulong id) { Target = target; _id = id; }
    public AudioAutomationTarget Target { get; }

    public unsafe void ReplacePoints(ReadOnlySpan<AudioAutomationPoint> points)
    {
        FfiAudioAutomationPoint[] native = Target.Resolve(points);
        fixed (FfiAudioAutomationPoint* pointer = native)
            AudioInterop.Check(NativeMethods.acacia_audio_automation_replace((byte)Target.Kind, Target.OwnerId, _id, (IntPtr)pointer, native.Length), "Automation replacement failed");
    }

    public void AddPoint(AudioAutomationPoint point)
    {
        FfiAudioAutomationPoint native = Target.Resolve(point);
        AudioInterop.Check(NativeMethods.acacia_audio_automation_add_point((byte)Target.Kind, Target.OwnerId, _id, native.DspSample, native.Value, native.Shape), "Automation point change failed");
    }

    public void RemovePoints(ulong first, ulong last)
    {
        ArgumentOutOfRangeException.ThrowIfLessThan(last, first);
        AudioInterop.Check(NativeMethods.acacia_audio_automation_remove_points((byte)Target.Kind, Target.OwnerId, _id, first, last), "Automation point removal failed");
    }

    /// <summary>Remove the curve and expose the current base control, including fades and snapshots.</summary>
    public void Cancel() => AudioInterop.Check(NativeMethods.acacia_audio_automation_cancel((byte)Target.Kind, Target.OwnerId, _id), "Automation cancellation failed");

    public unsafe AudioAutomationPoint[] Points
    {
        get
        {
            int count = NativeMethods.acacia_audio_automation_get_points((byte)Target.Kind, Target.OwnerId, _id, IntPtr.Zero, 0);
            for (int attempt = 0; attempt < 3; attempt++)
            {
                if (count < 0 || count > MaxPoints) throw new InvalidOperationException("Automation point read failed");
                var native = new FfiAudioAutomationPoint[count];
                int actual;
                fixed (FfiAudioAutomationPoint* pointer = native)
                    actual = NativeMethods.acacia_audio_automation_get_points((byte)Target.Kind, Target.OwnerId, _id, (IntPtr)pointer, native.Length);
                if (actual < 0 || actual > MaxPoints) throw new InvalidOperationException("Automation point read failed");
                if (actual <= count)
                {
                    var points = new AudioAutomationPoint[actual];
                    for (int i = 0; i < actual; i++) points[i] = new(native[i].DspSample, native[i].Value, (FadeShape)native[i].Shape);
                    return points;
                }
                count = actual;
            }
            throw new InvalidOperationException("Automation changed repeatedly during the read");
        }
    }
}

public static partial class Audio
{
    /// <summary>Replace the target's curve and invalidate its prior handle. Gain multiplies base gain and snapshots; pan overrides base pan. Endpoint values are held.</summary>
    public static unsafe AudioAutomation ScheduleAutomation(AudioAutomationTarget target, ReadOnlySpan<AudioAutomationPoint> points)
    {
        FfiAudioAutomationPoint[] native = target.Resolve(points);
        ulong id;
        fixed (FfiAudioAutomationPoint* pointer = native)
            AudioInterop.Check(NativeMethods.acacia_audio_automation_schedule((byte)target.Kind, target.OwnerId, (IntPtr)pointer, native.Length, (IntPtr)(&id)), "Automation scheduling failed");
        return new AudioAutomation(target, id);
    }
}
