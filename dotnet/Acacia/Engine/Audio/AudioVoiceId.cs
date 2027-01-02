namespace Acacia.Engine.Audio;

/// <summary>
/// A playing voice, which only the mixer gives out. The value is the number of the Rust <c>AudioVoiceId</c>; zero is no
/// voice.
/// </summary>
public readonly record struct AudioVoiceId
{
    internal AudioVoiceId(uint value) => Value = value;

    public uint Value { get; }

    public bool IsEmpty => Value == 0;

    public static AudioVoiceId Empty => default;

    internal uint NativeValue
    {
        get
        {
            if (IsEmpty)
                throw new InvalidOperationException("Audio voice handle is empty.");
            return Value;
        }
    }
}
