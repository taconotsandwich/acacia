namespace Acacia.Engine.Audio;

/// <summary>
/// What a voice is worth when the mixer runs out of voices; a higher value is kept longer. The default is 128.
/// </summary>
public readonly record struct AudioPriority
{
    private const byte DefaultValue = 128;

    // Kept relative to the default, so an unset priority is the default one.
    private readonly byte _offset;

    public AudioPriority(byte value) => _offset = (byte)(value ^ DefaultValue);

    public byte Value => (byte)(_offset ^ DefaultValue);

    public override string ToString() => $"{nameof(AudioPriority)} {{ {nameof(Value)} = {Value} }}";
}
