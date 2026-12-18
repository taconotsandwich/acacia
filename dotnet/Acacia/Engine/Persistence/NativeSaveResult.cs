namespace Acacia.Engine.Persistence;

/// <summary>What a native save call hands back: the bytes and schema of a slot, or a flag.</summary>
internal readonly record struct NativeSaveResult(bool Exists, byte[] Bytes, int SchemaVersion, bool BoolValue)
{
    public static NativeSaveResult Missing { get; } = new(false, Array.Empty<byte>(), 0, false);
}
