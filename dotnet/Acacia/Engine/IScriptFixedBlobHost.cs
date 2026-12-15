namespace Acacia.Engine;

/// <summary>
/// Reads and writes live fixed-field slots inside the native arena and
/// records the fields managed code changed.
/// </summary>
internal interface IScriptFixedBlobHost
{
    /// <summary>
    /// Returns whether <paramref name="blob"/> still matches its live native
    /// arena slot header.
    /// </summary>
    bool IsLive(ScriptFixedBlob blob);

    /// <summary>
    /// Looks up the slot coordinates of one exact script attachment. Returns
    /// <see cref="StatusCode.EntityDead"/> or <see cref="StatusCode.ScriptNotFound"/>
    /// when the attachment is gone, and <see cref="StatusCode.InvalidHandle"/>
    /// when another attachment replaced it.
    /// </summary>
    StatusCode Lookup(ScriptOwnerKey owner, out ScriptFixedBlob blob);

    /// <summary>
    /// Copies <paramref name="destination"/> bytes from <paramref name="blob"/>
    /// at <paramref name="offset"/> if its generation is still live.
    /// </summary>
    bool TryRead(ScriptFixedBlob blob, int offset, Span<byte> destination);

    /// <summary>
    /// Copies <paramref name="source"/> bytes into <paramref name="blob"/> at
    /// <paramref name="offset"/> if its generation is still live.
    /// </summary>
    bool TryWrite(ScriptFixedBlob blob, int offset, ReadOnlySpan<byte> source);

    /// <summary>
    /// Records written fields, <see cref="ScriptOwnerCache.FixedFieldPublishRecordWords"/>
    /// words per field. Throws <see cref="ScriptDispatchFatalException"/> when the
    /// host rejects them.
    /// </summary>
    void Publish(ReadOnlySpan<ulong> records);
}
