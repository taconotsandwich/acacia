namespace Acacia.Engine.Audio;

public abstract record AudioEffectParameterValue
{
    private AudioEffectParameterValue() { }

    public static implicit operator AudioEffectParameterValue(float value) => new Float(value);

    public static implicit operator AudioEffectParameterValue(int value) => new Integer(value);

    public static implicit operator AudioEffectParameterValue(bool value) => new Boolean(value);

    public sealed record Float(float Value) : AudioEffectParameterValue;

    public sealed record Integer(int Value) : AudioEffectParameterValue;

    public sealed record Boolean(bool Value) : AudioEffectParameterValue;

    public sealed record Data(ReadOnlyMemory<byte> Value) : AudioEffectParameterValue;
}
