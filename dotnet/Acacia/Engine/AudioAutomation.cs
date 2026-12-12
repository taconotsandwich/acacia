namespace Acacia.Engine;

/// <summary>A value at an absolute DSP sample; the automation target defines its meaning. Shape controls the transition to the following point.</summary>
public readonly record struct AudioAutomationPoint(ulong DspSample, float Value, FadeShape Shape = FadeShape.Linear)
{
    internal FfiAudioAutomationPoint ToNative()
    {
        RuntimeReferenceGuards.RequireFinite(Value, nameof(Value));
        if (!EnumGuards.IsDefined(Shape)) throw new ArgumentOutOfRangeException(nameof(Shape));
        return new FfiAudioAutomationPoint { DspSample = DspSample, Value = Value, Shape = (byte)Shape };
    }
}

public enum AudioAutomationTargetKind : byte { VoiceGain, VoicePan, BusGain, VoiceSend, BusSend, VoiceEffectParameter, BusEffectParameter, VoiceTransposition }

public readonly record struct AudioAutomationTarget
{
    private AudioAutomationTarget(AudioAutomationTargetKind kind, uint owner, uint destination = 0, bool preFader = false, ulong generation = 0, uint slot = 0, uint index = 0) { Kind = kind; OwnerId = owner; DestinationId = destination; PreFader = preFader; Generation = generation; Slot = slot; ParameterIndex = index; }
    public AudioAutomationTargetKind Kind { get; }
    internal uint OwnerId { get; }
    internal uint DestinationId { get; }
    public bool PreFader { get; }
    internal ulong Generation { get; }
    internal uint Slot { get; }
    internal uint ParameterIndex { get; }
    internal FfiAudioAutomationTarget ToNative() => new() { Generation = Generation, Slot = Slot, Index = ParameterIndex, Owner = OwnerId, Destination = DestinationId, Kind = (byte)Kind, Tap = PreFader ? (byte)1 : (byte)0 };
    public static AudioAutomationTarget VoiceGain(AudioVoice voice) => new(AudioAutomationTargetKind.VoiceGain, voice.Id.NativeValue);
    public static AudioAutomationTarget VoicePan(AudioVoice voice) => new(AudioAutomationTargetKind.VoicePan, voice.Id.NativeValue);
    /// <summary>Override independent transposition in -24..24 semitones. Clips and PCM streams retain their pitch processor's analysis window and lookahead. Cancellation restores the latest base value.</summary>
    public static AudioAutomationTarget VoiceTransposition(AudioVoice voice) => new(AudioAutomationTargetKind.VoiceTransposition, voice.Id.NativeValue);
    public static AudioAutomationTarget BusGain(AudioBus bus)
    {
        ArgumentNullException.ThrowIfNull(bus);
        return new(AudioAutomationTargetKind.BusGain, bus.Id.Value);
    }

    public static AudioAutomationTarget VoiceSend(AudioVoice voice, AudioBus destination, bool preFader = false)
    {
        ArgumentNullException.ThrowIfNull(destination);
        return new(AudioAutomationTargetKind.VoiceSend, voice.Id.NativeValue, destination.Id.Value, preFader);
    }
    public static AudioAutomationTarget BusSend(AudioBus source, AudioBus destination, bool preFader = false)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentNullException.ThrowIfNull(destination);
        return new(AudioAutomationTargetKind.BusSend, source.Id.Value, destination.Id.Value, preFader);
    }

    /// <summary>Override the base or snapshot float value, then add modulator offsets. Cancellation reveals the latest underlying value.</summary>
    public static AudioAutomationTarget EffectParameter(AudioEffect effect, int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        ArgumentOutOfRangeException.ThrowIfGreaterThanOrEqual(index, 64);
        FfiAudioEffectHandle handle = effect.RequireHandle();
        return new(handle.TargetKind == 0 ? AudioAutomationTargetKind.BusEffectParameter : AudioAutomationTargetKind.VoiceEffectParameter,
            handle.TargetId, generation: handle.Generation, slot: handle.Slot, index: (uint)index);
    }

    internal FfiAudioAutomationPoint Resolve(AudioAutomationPoint point)
    {
        FfiAudioAutomationPoint native = point.ToNative();
        if (Kind == AudioAutomationTargetKind.VoicePan)
        {
            ArgumentOutOfRangeException.ThrowIfLessThan(point.Value, -1);
            ArgumentOutOfRangeException.ThrowIfGreaterThan(point.Value, 1);
        }
        else if (Kind == AudioAutomationTargetKind.VoiceTransposition)
        {
            ArgumentOutOfRangeException.ThrowIfLessThan(point.Value, -24);
            ArgumentOutOfRangeException.ThrowIfGreaterThan(point.Value, 24);
        }
        else if (Kind is not AudioAutomationTargetKind.VoiceEffectParameter and not AudioAutomationTargetKind.BusEffectParameter)
            AudioGuards.RequireNonNegative(point.Value, nameof(point.Value));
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
        FfiAudioAutomationTarget target = Target.ToNative();
        FfiAudioAutomationPoint[] native = Target.Resolve(points);
        fixed (FfiAudioAutomationPoint* pointer = native)
            AudioInterop.Check(NativeMethods.acacia_audio_automation_replace((IntPtr)(&target), _id, (IntPtr)pointer, native.Length), "Automation replacement failed");
    }

    public unsafe void AddPoint(AudioAutomationPoint point)
    {
        FfiAudioAutomationTarget target = Target.ToNative();
        FfiAudioAutomationPoint native = Target.Resolve(point);
        AudioInterop.Check(NativeMethods.acacia_audio_automation_add_point((IntPtr)(&target), _id, native.DspSample, native.Value, native.Shape), "Automation point change failed");
    }

    public unsafe void RemovePoints(ulong first, ulong last)
    {
        FfiAudioAutomationTarget target = Target.ToNative();
        ArgumentOutOfRangeException.ThrowIfLessThan(last, first);
        AudioInterop.Check(NativeMethods.acacia_audio_automation_remove_points((IntPtr)(&target), _id, first, last), "Automation point removal failed");
    }

    /// <summary>Remove the curve and expose the current base control, including fades and snapshots.</summary>
    public unsafe void Cancel()
    {
        FfiAudioAutomationTarget target = Target.ToNative();
        AudioInterop.Check(NativeMethods.acacia_audio_automation_cancel((IntPtr)(&target), _id), "Automation cancellation failed");
    }

    public unsafe AudioAutomationPoint[] Points
    {
        get
        {
            FfiAudioAutomationTarget target = Target.ToNative();
            int count = NativeMethods.acacia_audio_automation_get_points((IntPtr)(&target), _id, IntPtr.Zero, 0);
            for (int attempt = 0; attempt < 3; attempt++)
            {
                if (count < 0 || count > MaxPoints) throw new InvalidOperationException("Automation point read failed");
                var native = new FfiAudioAutomationPoint[count];
                int actual;
                fixed (FfiAudioAutomationPoint* pointer = native)
                    actual = NativeMethods.acacia_audio_automation_get_points((IntPtr)(&target), _id, (IntPtr)pointer, native.Length);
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
    /// <summary>Replace the target's curve and invalidate its prior handle. Gain and sends multiply their base levels; pan, transposition and effect parameters override their base values. Modulators combine afterward in slot order. Endpoint values are held.</summary>
    public static unsafe AudioAutomation ScheduleAutomation(AudioAutomationTarget target, ReadOnlySpan<AudioAutomationPoint> points)
    {
        FfiAudioAutomationTarget nativeTarget = target.ToNative();
        FfiAudioAutomationPoint[] native = target.Resolve(points);
        ulong id;
        fixed (FfiAudioAutomationPoint* pointer = native)
            AudioInterop.Check(NativeMethods.acacia_audio_automation_schedule((IntPtr)(&nativeTarget), (IntPtr)pointer, native.Length, (IntPtr)(&id)), "Automation scheduling failed");
        return new AudioAutomation(target, id);
    }
}
