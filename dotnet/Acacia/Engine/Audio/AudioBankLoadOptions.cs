namespace Acacia.Engine.Audio;

/// <summary>MaxFrames bounds buffered decoding and scans of streams without
/// a declared length. Known-length streaming accepts zero.</summary>
public readonly record struct AudioBankLoadOptions(AudioCodec Codec, AudioClipLoadType LoadType, ulong MaxFrames)
{
    internal void Validate()
    {
        EnumGuards.ThrowIfUndefined(Codec, nameof(Codec));
        EnumGuards.ThrowIfUndefined(LoadType, nameof(LoadType));
        AudioGuards.RequireParameter(
            LoadType != AudioClipLoadType.Buffer || MaxFrames != 0,
            "audio bank",
            "buffered bank loads require a positive frame bound"
        );
    }
}
