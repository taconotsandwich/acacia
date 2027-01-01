namespace Acacia.Engine.Audio;

/// <summary>The value an automation curve moves.</summary>
public abstract record AudioAutomationTarget
{
    private AudioAutomationTarget() { }

    /// <summary>Multiplies the voice's base gain and volume fades before modulation.</summary>
    public sealed record VoiceGain(AudioVoiceId Voice) : AudioAutomationTarget;

    /// <summary>Overrides base pan in -1..1 before modulation; cancellation reveals the current base pan.</summary>
    public sealed record VoicePan(AudioVoiceId Voice) : AudioAutomationTarget;

    /// <summary>
    /// Overrides independent transposition in -24..24 semitones. Clips and PCM streams retain their pitch processor's
    /// analysis window and lookahead. Cancellation restores the latest base value.
    /// </summary>
    public sealed record VoiceTransposition(AudioVoiceId Voice) : AudioAutomationTarget;

    /// <summary>Multiplies bus gain, fades, snapshots and VCA gain.</summary>
    public sealed record BusGain(AudioBusId Bus) : AudioAutomationTarget;

    /// <summary>Multiplies an existing voice send's base level before modulation.</summary>
    public sealed record VoiceSend(AudioVoiceId Voice, AudioBusId Bus, AudioSendTap Tap = AudioSendTap.PostFader)
        : AudioAutomationTarget;

    /// <summary>Multiplies an existing bus send's base level at the source bus's DSP sample.</summary>
    public sealed record BusSend(
        AudioBusId Source,
        AudioBusId Destination,
        AudioSendTap Tap = AudioSendTap.PostFader
    ) : AudioAutomationTarget;

    /// <summary>
    /// Overrides the base or snapshot value of a float parameter with fixed latency, then adds modulator offsets.
    /// Cancellation reveals the latest underlying value.
    /// </summary>
    public sealed record EffectParameter(AudioEffect Effect, AudioEffectParameterId Parameter) : AudioAutomationTarget;

    internal FfiAudioAutomationTarget ToNative() =>
        this switch
        {
            VoiceGain target => new() { Kind = 0, Owner = target.Voice.NativeValue },
            VoicePan target => new() { Kind = 1, Owner = target.Voice.NativeValue },
            BusGain target => new() { Kind = 2, Owner = target.Bus.Value },
            VoiceSend target => new()
            {
                Kind = 3,
                Owner = target.Voice.NativeValue,
                Destination = target.Bus.Value,
                Tap = Code(target.Tap),
            },
            BusSend target => new()
            {
                Kind = 4,
                Owner = target.Source.Value,
                Destination = target.Destination.Value,
                Tap = Code(target.Tap),
            },
            VoiceTransposition target => new() { Kind = 7, Owner = target.Voice.NativeValue },
            EffectParameter target => EffectToNative(target),
            _ => throw new InvalidOperationException("Unknown audio automation target."),
        };

    private static byte Code(AudioSendTap tap) => tap == AudioSendTap.PreFader ? (byte)1 : (byte)0;

    private static FfiAudioAutomationTarget EffectToNative(EffectParameter target)
    {
        FfiAudioEffectHandle handle = target.Effect.RequireHandle();
        return new()
        {
            Kind = handle.TargetKind == 0 ? (byte)6 : (byte)5,
            Owner = handle.TargetId,
            Generation = handle.Generation,
            Slot = handle.Slot,
            Parameter = target.Parameter.RequireCode(),
        };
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
            this switch
            {
                VoicePan => value is >= -1 and <= 1,
                VoiceTransposition => value is >= -24 and <= 24,
                EffectParameter => true,
                _ => value >= 0,
            },
            "automation points",
            "automation value is outside the target range"
        );
}
