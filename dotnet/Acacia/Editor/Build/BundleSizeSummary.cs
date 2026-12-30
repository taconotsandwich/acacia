namespace Acacia.Editor.Build;

/// <summary>Per-component uncompressed on-disk byte counts for a produced player bundle.</summary>
public sealed record BundleSizeSummary(
    string Root,
    ulong ExeBytes,
    ulong? StaticLibBytes,
    ulong ScriptsBytes,
    ulong DataBytes,
    IReadOnlyList<BundleSizeGroup> Groups,
    ulong OtherBytes,
    ulong TotalBytes
);
