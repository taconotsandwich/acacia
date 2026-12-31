namespace Acacia.Engine.Audio;

public readonly record struct MidiBankOptions
{
    public MidiBankOptions() { }

    public uint MaxFileBytes { get; init; } = 67_108_864;
    public uint MaxDecodedBytes { get; init; } = 268_435_456;
    public uint MaxSamples { get; init; } = 4096;
    public uint MaxInstruments { get; init; } = 4096;
    public uint MaxRegions { get; init; } = 65_536;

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
