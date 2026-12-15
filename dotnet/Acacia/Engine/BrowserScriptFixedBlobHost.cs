namespace Acacia.Engine;

#if ACACIA_BROWSER
internal sealed unsafe class BrowserScriptFixedBlobHost : IScriptFixedBlobHost
{
    private BrowserScriptFixedBlobHost()
    {
    }

    internal static BrowserScriptFixedBlobHost Instance { get; } = new();

    public bool IsLive(ScriptFixedBlob blob)
        => blob.Generation != 0 &&
            NativeMethods.acacia_web_fixed_arena_read(
                blob.Page,
                blob.WordOffset,
                blob.Generation,
                0,
                IntPtr.Zero,
                0) != 0;

    public StatusCode Lookup(ScriptOwnerKey owner, out ScriptFixedBlob blob)
        => ScriptFixedBlobHostOperations.Lookup(owner, out blob);

    public bool TryRead(ScriptFixedBlob blob, int offset, Span<byte> destination)
    {
        if (offset < 0)
            throw new ArgumentOutOfRangeException(nameof(offset));
        if (blob.Generation == 0 ||
            (ulong)(uint)offset + (ulong)(uint)destination.Length > blob.Length)
        {
            return false;
        }
        if (destination.IsEmpty)
            return IsLive(blob);
        fixed (byte* pointer = destination)
        {
            return NativeMethods.acacia_web_fixed_arena_read(
                blob.Page,
                blob.WordOffset,
                blob.Generation,
                (uint)offset,
                (IntPtr)pointer,
                (uint)destination.Length) != 0;
        }
    }

    public bool TryWrite(ScriptFixedBlob blob, int offset, ReadOnlySpan<byte> source)
    {
        if (offset < 0)
            throw new ArgumentOutOfRangeException(nameof(offset));
        if (blob.Generation == 0 ||
            (ulong)(uint)offset + (ulong)(uint)source.Length > blob.Length)
        {
            return false;
        }
        if (source.IsEmpty)
            return IsLive(blob);
        fixed (byte* pointer = source)
        {
            return NativeMethods.acacia_web_fixed_arena_write(
                blob.Page,
                blob.WordOffset,
                blob.Generation,
                (uint)offset,
                (IntPtr)pointer,
                (uint)source.Length) != 0;
        }
    }

    public void Publish(ReadOnlySpan<ulong> records)
        => ScriptFixedBlobHostOperations.Publish(records);
}
#endif
