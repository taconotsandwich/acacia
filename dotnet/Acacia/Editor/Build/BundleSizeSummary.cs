namespace Acacia.Editor.Build;

/// <summary>Per-component uncompressed on-disk byte counts for a produced player bundle.</summary>
public sealed record BundleSizeSummary(
    string Root,
    long ExeBytes,
    long? StaticLibBytes,
    long ScriptsBytes,
    long DataBytes,
    IReadOnlyList<BundleSizeGroup> Groups,
    long OtherBytes,
    long TotalBytes
);
