namespace Acacia.Engine.Audio;

public readonly record struct MidiBankOptions
{
    public MidiBankOptions() { }

    public uint MaxFileBytes { get; init; } = 67_108_864;
    public uint MaxDecodedBytes { get; init; } = 268_435_456;
    public uint MaxSamples { get; init; } = 4096;
    public uint MaxInstruments { get; init; } = 4096;
    public uint MaxRegions { get; init; } = 65_536;

    public void Validate()
    {
        if (MaxFileBytes is < 12 or > 536_870_912)
            throw new ArgumentOutOfRangeException(nameof(MaxFileBytes));
        if (MaxDecodedBytes is < 4 or > 536_870_912)
            throw new ArgumentOutOfRangeException(nameof(MaxDecodedBytes));
        if (MaxSamples is 0 or > 65_536)
            throw new ArgumentOutOfRangeException(nameof(MaxSamples));
        if (MaxInstruments is 0 or > 16_384)
            throw new ArgumentOutOfRangeException(nameof(MaxInstruments));
        if (MaxRegions is 0 or > 262_144)
            throw new ArgumentOutOfRangeException(nameof(MaxRegions));
    }

    internal FfiMidiBankOptions ToNative()
    {
        Validate();
        return new()
        {
            MaxFileBytes = MaxFileBytes,
            MaxDecodedBytes = MaxDecodedBytes,
            MaxSamples = MaxSamples,
            MaxInstruments = MaxInstruments,
            MaxRegions = MaxRegions,
        };
    }
}
