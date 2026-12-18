namespace Acacia.Engine.Audio;

public readonly record struct MidiKeyRange(byte Low, byte High)
{
    public MidiKeyRange()
        : this(0, 127) { }

    public bool Contains(byte key) => key >= Low && key <= High;
}
