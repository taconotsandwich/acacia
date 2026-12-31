namespace Acacia.Engine.Audio;

public readonly record struct AudioAutomationTarget
{
    private AudioAutomationTarget(
        AudioAutomationTargetKind kind,
        uint owner,
        uint destination = 0,
        bool preFader = false,
        ulong generation = 0,
        uint slot = 0,
        uint index = 0
    )
    {
        Kind = kind;
        OwnerId = owner;
        DestinationId = destination;
        PreFader = preFader;
        Generation = generation;
        Slot = slot;
        ParameterIndex = index;
    }

    public AudioAutomationTargetKind Kind { get; }
    internal uint OwnerId { get; }
    internal uint DestinationId { get; }
    public bool PreFader { get; }
    internal ulong Generation { get; }
    internal uint Slot { get; }
    internal uint ParameterIndex { get; }

    internal FfiAudioAutomationTarget ToNative() =>
        new()
        {
            Generation = Generation,
            Slot = Slot,
            Index = ParameterIndex,
            Owner = OwnerId,
            Destination = DestinationId,
            Kind = (byte)Kind,
            Tap = PreFader ? (byte)1 : (byte)0,
        };

    public static AudioAutomationTarget VoiceGain(AudioVoice voice) =>
        new(AudioAutomationTargetKind.VoiceGain, voice.Id.NativeValue);

    public static AudioAutomationTarget VoicePan(AudioVoice voice) =>
        new(AudioAutomationTargetKind.VoicePan, voice.Id.NativeValue);

    /// <summary>
    /// Override independent transposition in -24..24 semitones. Clips and PCM streams retain their pitch processor's
    /// analysis window and lookahead. Cancellation restores the latest base value.
    /// </summary>
    public static AudioAutomationTarget VoiceTransposition(AudioVoice voice) =>
        new(AudioAutomationTargetKind.VoiceTransposition, voice.Id.NativeValue);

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

    /// <summary>
    /// Override the base or snapshot float value, then add modulator offsets. Cancellation reveals the latest
    /// underlying value.
    /// </summary>
    public static AudioAutomationTarget EffectParameter(AudioEffect effect, int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        AudioGuards.RequireParameter(index < 64, "automation", "requires a float effect parameter");
        FfiAudioEffectHandle handle = effect.RequireHandle();
        return new(
            handle.TargetKind == 0
                ? AudioAutomationTargetKind.BusEffectParameter
                : AudioAutomationTargetKind.VoiceEffectParameter,
            handle.TargetId,
            generation: handle.Generation,
            slot: handle.Slot,
            index: (uint)index
        );
    }

    internal FfiAudioAutomationPoint Resolve(AudioAutomationPoint point)
    {
        FfiAudioAutomationPoint native = point.ToNative();
        RequireInRange(point.Value);
        return native;
    }

    internal FfiAudioAutomationPoint[] Resolve(ReadOnlySpan<AudioAutomationPoint> points)
    {
        AudioGuards.RequireParameter(
            points.Length <= AudioAutomation.MaxPoints,
            "automation points",
            "too many automation points"
        );
        var native = new FfiAudioAutomationPoint[points.Length];
        for (int i = 0; i < points.Length; i++)
        {
            native[i] = points[i].ToNative();
            AudioGuards.RequireParameter(
                i == 0 || points[i].DspSample > points[i - 1].DspSample,
                "automation points",
                "automation points must have strictly increasing samples"
            );
        }
        foreach (AudioAutomationPoint point in points)
            RequireInRange(point.Value);
        return native;
    }

    private void RequireInRange(float value) =>
        AudioGuards.RequireParameter(
            Kind switch
            {
                AudioAutomationTargetKind.VoicePan => value is >= -1 and <= 1,
                AudioAutomationTargetKind.VoiceTransposition => value is >= -24 and <= 24,
                AudioAutomationTargetKind.VoiceEffectParameter or AudioAutomationTargetKind.BusEffectParameter => true,
                _ => value >= 0,
            },
            "automation points",
            "automation value is outside the target range"
        );
}
