namespace Acacia.Engine.Audio;

public readonly record struct MidiBankOptions
{
    private readonly int? _maxFileBytes;
    private readonly int? _maxDecodedBytes;
    private readonly int? _maxSamples;
    private readonly int? _maxInstruments;
    private readonly int? _maxRegions;

    public int MaxFileBytes
    {
        get => _maxFileBytes ?? 67_108_864;
        init => _maxFileBytes = Unset.Store<int>(value, 67_108_864);
    }
    public int MaxDecodedBytes
    {
        get => _maxDecodedBytes ?? 268_435_456;
        init => _maxDecodedBytes = Unset.Store<int>(value, 268_435_456);
    }
    public int MaxSamples
    {
        get => _maxSamples ?? 4096;
        init => _maxSamples = Unset.Store<int>(value, 4096);
    }
    public int MaxInstruments
    {
        get => _maxInstruments ?? 4096;
        init => _maxInstruments = Unset.Store<int>(value, 4096);
    }
    public int MaxRegions
    {
        get => _maxRegions ?? 65_536;
        init => _maxRegions = Unset.Store<int>(value, 65_536);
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
            MaxFileBytes = (uint)MaxFileBytes,
            MaxDecodedBytes = (uint)MaxDecodedBytes,
            MaxSamples = (uint)MaxSamples,
            MaxInstruments = (uint)MaxInstruments,
            MaxRegions = (uint)MaxRegions,
        };
    }
}
