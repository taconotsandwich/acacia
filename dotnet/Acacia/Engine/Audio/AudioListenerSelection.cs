namespace Acacia.Engine.Audio;

/// <summary>
/// The listener slots a voice is heard through, one bit per slot, and how they blend. Unset, it is heard through the
/// nearest of all of them.
/// </summary>
public readonly record struct AudioListenerSelection
{
    private readonly byte? _mask;

    public AudioListenerSelection(byte mask = byte.MaxValue, AudioListenerBlend blend = AudioListenerBlend.Nearest)
    {
        Mask = mask;
        Blend = blend;
    }

    /// <summary>One bit per listener slot. Defaults to every slot.</summary>
    public byte Mask
    {
        get => _mask ?? byte.MaxValue;
        init => _mask = AudioUnset.Store<byte>(value, byte.MaxValue);
    }

    public AudioListenerBlend Blend { get; init; }

    internal void Validate()
    {
        if (Blend > AudioListenerBlend.Weighted)
            throw new ArgumentOutOfRangeException(nameof(Blend));
    }
}
