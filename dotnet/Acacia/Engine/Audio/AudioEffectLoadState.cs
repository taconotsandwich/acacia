#nullable enable

namespace Acacia.Engine.Audio;

/// <summary>Whether an effect, or the effects of a preset, have what they need to process sound.</summary>
public abstract record AudioEffectLoadState
{
    private AudioEffectLoadState() { }

    /// <summary>The effect processes.</summary>
    public sealed record Ready : AudioEffectLoadState;

    /// <summary>The convolution has no impulse response.</summary>
    public sealed record NeedsImpulse : AudioEffectLoadState;

    /// <summary>A sound the effect needs is loading.</summary>
    public sealed record Loading : AudioEffectLoadState;

    /// <summary>A sound the effect needs did not load.</summary>
    public sealed record Failed(string Error) : AudioEffectLoadState;

    /// <summary>The state a native read answered, or null for a failed read. Only a failure reads the text.</summary>
    internal static AudioEffectLoadState? FromNative(int state, Func<string> error) =>
        state switch
        {
            0 => new Ready(),
            1 => new NeedsImpulse(),
            2 => new Loading(),
            3 => new Failed(error()),
            _ => null,
        };
}
