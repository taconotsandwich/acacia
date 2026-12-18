namespace Acacia.Engine.Audio;

public abstract record AudioEffectParameterShape
{
    private AudioEffectParameterShape() { }

    public sealed record Float(float Min, float Max, float Default) : AudioEffectParameterShape;

    public sealed record Integer(int Min, int Max, int Default) : AudioEffectParameterShape;

    public sealed record Boolean(bool Default) : AudioEffectParameterShape;

    public sealed record Data(int MaxBytes, ReadOnlyMemory<byte> Default) : AudioEffectParameterShape;

    internal static AudioEffectParameterShape FromNative(
        in FfiAudioEffectParameterInfo info,
        ReadOnlyMemory<byte> data
    ) =>
        info.Shape switch
        {
            0 => new Float(info.FloatMin, info.FloatMax, info.FloatDefault),
            1 => new Integer(info.IntMin, info.IntMax, info.IntDefault),
            2 => new Boolean(info.BoolDefault != 0),
            3 => new Data(checked((int)info.DataMaxBytes), data),
            _ => throw new InvalidOperationException("Unknown audio parameter shape."),
        };
}
