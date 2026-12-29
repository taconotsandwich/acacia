namespace Acacia.Editor.Build;

/// <summary>Uncompressed on-disk byte size of one content group in a player bundle.</summary>
public sealed record BundleSizeGroup(string Name, ulong Bytes);
