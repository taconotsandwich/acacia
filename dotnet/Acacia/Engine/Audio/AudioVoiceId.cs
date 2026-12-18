namespace Acacia.Engine.Audio;

/// <summary>Runtime identifier for a playing audio voice.</summary>
public readonly record struct AudioVoiceId(uint Value)
{
    public bool IsEmpty => Value == 0;

    public static AudioVoiceId Empty => default;

    internal uint NativeValue
    {
        get
        {
            if (IsEmpty)
                throw new InvalidOperationException("Audio voice handle is empty.");
            return Value - 1u;
        }
    }

    internal static AudioVoiceId FromNative(uint value) => new(checked(value + 1u));
}
