namespace Acacia.Engine;

internal sealed class ScriptCachedDynamicField
{
    private object? _parsedIdentity;
    private object? _parsedValue;
    private ulong _managedVersion;
    private byte[] _bytes;
    private byte[]? _pendingBytes;
    private ulong _pendingVersionBefore;
    private ScriptDynamicFieldFlags _pendingFlagsBefore;

    internal ScriptCachedDynamicField(
        ScriptDynamicEncoding encoding,
        ScriptDynamicFieldFlags flags,
        ulong revision,
        byte[] bytes)
    {
        Encoding = encoding;
        Flags = flags;
        Revision = revision;
        _bytes = bytes;
        _managedVersion = revision;
    }

    internal ScriptDynamicEncoding Encoding { get; private set; }

    internal ScriptDynamicFieldFlags Flags { get; private set; }

    internal ulong Revision { get; private set; }

    internal byte[] Bytes => _pendingBytes ?? _bytes;

    internal ulong ManagedVersion => _managedVersion;

    internal bool HasPending => _pendingBytes is not null;

    internal T GetOrCreateParsed<T>(object identity, Func<ReadOnlyMemory<byte>, T> parser)
    {
        ArgumentNullException.ThrowIfNull(identity);
        ArgumentNullException.ThrowIfNull(parser);
        if (ReferenceEquals(_parsedIdentity, identity) && _parsedValue is T parsed)
            return parsed;
        T created = parser(Bytes);
        _parsedIdentity = identity;
        _parsedValue = created;
        return created;
    }

    internal void StagePending(byte[] bytes)
    {
        ArgumentNullException.ThrowIfNull(bytes);
        if (_pendingBytes is null)
        {
            _pendingVersionBefore = _managedVersion;
            _pendingFlagsBefore = Flags;
        }
        _pendingBytes = bytes;
        if (Encoding != ScriptDynamicEncoding.Opaque)
        {
            bool encodedNull = bytes.Length >= sizeof(int) &&
                System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(bytes) == -1;
            Flags = encodedNull
                ? Flags | ScriptDynamicFieldFlags.IsNull
                : Flags & ~ScriptDynamicFieldFlags.IsNull;
        }
        _parsedIdentity = null;
        _parsedValue = null;
        BumpManagedVersion();
    }

    internal void DiscardPending()
    {
        if (_pendingBytes is null)
            return;
        _pendingBytes = null;
        Flags = _pendingFlagsBefore;
        _managedVersion = _pendingVersionBefore;
        _pendingVersionBefore = 0;
        _pendingFlagsBefore = ScriptDynamicFieldFlags.None;
        _parsedIdentity = null;
        _parsedValue = null;
    }

    // A skipped same-value write still restamps, so every set invalidates enumerators.
    internal void Restamp() => BumpManagedVersion();

    internal void Install(
        ScriptDynamicEncoding encoding,
        ScriptDynamicFieldFlags flags,
        ulong revision,
        byte[] bytes)
    {
        Encoding = encoding;
        Flags = flags;
        Revision = revision;
        _bytes = bytes;
        _pendingBytes = null;
        _pendingVersionBefore = 0;
        _pendingFlagsBefore = ScriptDynamicFieldFlags.None;
        _parsedIdentity = null;
        _parsedValue = null;
        BumpManagedVersion(revision);
    }

    internal void InstallMetadata(
        ScriptDynamicEncoding encoding,
        ScriptDynamicFieldFlags flags,
        ulong revision)
    {
        Encoding = encoding;
        Revision = revision;
        if (_pendingBytes is null)
            Flags = flags;
        else
            _pendingFlagsBefore = flags;
        if (_managedVersion < revision)
            _managedVersion = revision;
    }

    internal void Commit(ulong revision)
    {
        if (_pendingBytes is not null)
        {
            _bytes = _pendingBytes;
            _pendingBytes = null;
            _pendingVersionBefore = 0;
            _pendingFlagsBefore = ScriptDynamicFieldFlags.None;
        }
        Revision = revision;
        if (_managedVersion == 0)
            _managedVersion = revision == 0 ? 1 : revision;
    }

    private void BumpManagedVersion(ulong floor = 0)
    {
        _managedVersion = unchecked(_managedVersion + 1);
        if (_managedVersion == 0 || _managedVersion < floor)
            _managedVersion = floor == 0 ? 1 : floor;
    }
}
