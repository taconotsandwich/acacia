namespace Acacia.Engine.Audio;

public readonly record struct AudioListenerSelection(byte Mask, AudioListenerBlend Blend)
{
    public AudioListenerSelection()
        : this(byte.MaxValue, AudioListenerBlend.Nearest) { }

    internal void Validate()
    {
        if (Blend > AudioListenerBlend.Weighted)
            throw new ArgumentOutOfRangeException(nameof(Blend));
    }
}
