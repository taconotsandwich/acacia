namespace Acacia.Engine.Audio;

public readonly record struct MidiBankOptions
{
    private readonly uint? _maxFileBytes;
    private readonly uint? _maxDecodedBytes;
    private readonly uint? _maxSamples;
    private readonly uint? _maxInstruments;
    private readonly uint? _maxRegions;

    public uint MaxFileBytes
    {
        get => _maxFileBytes ?? 67_108_864;
        init => _maxFileBytes = AudioUnset.Store<uint>(value, 67_108_864);
    }
    public uint MaxDecodedBytes
    {
        get => _maxDecodedBytes ?? 268_435_456;
        init => _maxDecodedBytes = AudioUnset.Store<uint>(value, 268_435_456);
    }
    public uint MaxSamples
    {
        get => _maxSamples ?? 4096;
        init => _maxSamples = AudioUnset.Store<uint>(value, 4096);
    }
    public uint MaxInstruments
    {
        get => _maxInstruments ?? 4096;
        init => _maxInstruments = AudioUnset.Store<uint>(value, 4096);
    }
    public uint MaxRegions
    {
        get => _maxRegions ?? 65_536;
        init => _maxRegions = AudioUnset.Store<uint>(value, 65_536);
    }

    public void Validate() =>
        AudioGuards.RequireParameter(
            MaxFileBytes is >= 12 and <= 536_870_912
                && MaxDecodedBytes is >= 4 and <= 536_870_912
                && MaxSamples is >= 1 and <= 65_536
                && MaxInstruments is >= 1 and <= 16_384
                && MaxRegions is >= 1 and <= 262_144,
            "MIDI sample bank",
            "sample-bank limits exceed their supported ranges"
        );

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
