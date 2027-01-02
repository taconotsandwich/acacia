#nullable enable

namespace Acacia.Engine.Audio;

public readonly record struct AudioConcurrencyDecision(
    AudioConcurrencyDecisionKind Kind,
    AudioConcurrencyPlayback Playback,
    AudioConcurrencyPlayback? Replacement,
    AudioOwnerId? Owner,
    AudioConcurrencyScope Scope,
    string Name,
    AudioConcurrencyReason Reason,
    AudioConcurrencyRule? Rule,
    ulong DspSample,
    int SampleRate
)
{
    internal static AudioConcurrencyDecision DecodeEngineEvent(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        var reader = new ArenaSpanReader(payload);
        byte kind = reader.ReadU8();
        byte playbackKind = reader.ReadU8();
        byte replacementKind = reader.ReadU8();
        byte scope = reader.ReadU8();
        byte reason = reader.ReadU8();
        byte rule = reader.ReadU8();
        string name = reader.ReadString();
        uint sampleRate = evt.U320;
        uint playback = evt.U321;
        uint replacement = evt.U322;
        if (
            !EnumGuards.IsDefined((AudioConcurrencyDecisionKind)kind)
            || AudioConcurrencyPlayback.FromNative(playbackKind, playback) is not { } started
            || !EnumGuards.IsDefined((AudioConcurrencyScope)scope)
            || !EnumGuards.IsDefined((AudioConcurrencyReason)reason)
            || (rule != byte.MaxValue && !EnumGuards.IsDefined((AudioConcurrencyRule)rule))
            || sampleRate == 0
        )
            throw new InvalidOperationException("Invalid native concurrency decision.");
        bool stolen = kind == (byte)AudioConcurrencyDecisionKind.Stolen;
        AudioConcurrencyPlayback? replaced = stolen
            ? AudioConcurrencyPlayback.FromNative(replacementKind, replacement)
            : null;
        if (stolen ? replaced is null : replacementKind != byte.MaxValue)
            throw new InvalidOperationException("Invalid native concurrency replacement.");
        return new(
            (AudioConcurrencyDecisionKind)kind,
            started,
            replaced,
            AudioOwnerId.FromNative(evt.SourceId),
            (AudioConcurrencyScope)scope,
            name,
            (AudioConcurrencyReason)reason,
            rule == byte.MaxValue ? null : (AudioConcurrencyRule)rule,
            evt.U64Aux,
            (int)sampleRate
        );
    }
}
