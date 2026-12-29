using System.Security.Cryptography;
using System.Text;
using Acacia.Engine;
using WindowMaxSize = Acacia.Editor.EditorPluginBootstrap.EditorWindowMaxSize;
using WindowProperties = Acacia.Editor.EditorPluginBootstrap.EditorWindowProperties;
using WindowSize = Acacia.Editor.EditorPluginBootstrap.EditorWindowSize;
using WindowState = Acacia.Editor.EditorPluginBootstrap.EditorWindowState;

namespace Acacia.Editor;

internal sealed class EditorWindowStateStore
{
    private static ReadOnlySpan<byte> Magic => "AEWS"u8;
    private static ReadOnlySpan<byte> EntryMagic => "ACWS"u8;
    internal const ushort Version = 0;
    internal const ushort EntryVersion = 0;
    internal const ushort CodecVersion = 0;
    private const int MaximumBytes = 16 * 1024 * 1024;
    private const int MaximumWindows = 4096;
    private static readonly Encoding StrictUtf8 = RuntimeReferenceGuards.StrictUtf8;
    private readonly string _projectIdentity;
    private readonly string _file;

    private sealed record RawEntry(string Provider, string Id, string DeclarationId, string TypeName, byte[] Payload);

    internal EditorWindowStateStore(EditorWindowStateLocation location)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(location.ProjectIdentity);
        ArgumentException.ThrowIfNullOrWhiteSpace(location.File);
        if (!Path.IsPathFullyQualified(location.File))
            throw new ArgumentException("Window state storage requires an absolute path.", nameof(location));
        _projectIdentity = location.ProjectIdentity;
        _file = Path.GetFullPath(location.File);
    }

    internal IReadOnlyList<WindowState> Read() =>
        ReadAll()
            .Where(entry => entry.Provider == "CoreClr")
            .Select(entry =>
            {
                (byte[] fields, WindowProperties? properties) = DecodeCoreClrPayload(entry.Payload);
                return new WindowState(entry.Id, entry.DeclarationId, entry.TypeName, fields, properties);
            })
            .ToArray();

    private IReadOnlyList<RawEntry> ReadAll()
    {
        FileStream stream;
        try
        {
            stream = System.IO.File.OpenRead(_file);
        }
        catch (FileNotFoundException)
        {
            return Array.Empty<RawEntry>();
        }
        catch (DirectoryNotFoundException)
        {
            return Array.Empty<RawEntry>();
        }
        using (stream)
        using (var reader = new BinaryReader(stream, StrictUtf8))
        {
            if (stream.Length < 44 || stream.Length > MaximumBytes)
                throw new InvalidDataException("Invalid window state file size.");
            if (!reader.ReadBytes(4).AsSpan().SequenceEqual(Magic))
                throw new InvalidDataException("Unsupported window state format.");
            ushort version = reader.ReadUInt16();
            if (version != Version)
                throw new InvalidDataException($"Window state: unsupported version {version}; expected {Version}.");
            ushort codec = reader.ReadUInt16();
            if (codec != CodecVersion)
                throw new InvalidDataException(
                    $"Window state codec: unsupported version {codec}; expected {CodecVersion}."
                );
            int length = reader.ReadInt32();
            if (length < 0 || length != stream.Length - stream.Position - 32)
                throw new InvalidDataException("Invalid window state body length.");
            byte[] body = reader.ReadBytes(length);
            byte[] checksum = reader.ReadBytes(32);
            if (body.Length != length || !CryptographicOperations.FixedTimeEquals(SHA256.HashData(body), checksum))
                throw new InvalidDataException("Window state checksum mismatch.");
            return ReadBody(body);
        }
    }

    private IReadOnlyList<RawEntry> ReadBody(byte[] body)
    {
        using var stream = new MemoryStream(body, false);
        using var reader = new BinaryReader(stream, StrictUtf8);
        if (!string.Equals(reader.ReadString(), _projectIdentity, StringComparison.Ordinal))
            throw new InvalidDataException("Window state belongs to another project.");
        int count = reader.ReadInt32();
        if (count < 0 || count > MaximumWindows)
            throw new InvalidDataException("Invalid window state instance count.");
        var entries = new List<RawEntry>(count);
        var ids = new HashSet<string>(StringComparer.Ordinal);
        for (int index = 0; index < count; index++)
        {
            string provider = reader.ReadString();
            if (provider is not ("CoreClr" or "Linked"))
                throw new InvalidDataException("Unknown window state provider.");
            string id = reader.ReadString();
            string declaration = reader.ReadString();
            string type = reader.ReadString();
            ValidateIdentity(id, declaration, type, provider);
            if (!ids.Add(provider + "\0" + id))
                throw new InvalidDataException("Duplicate window state instance id.");
            int length = reader.ReadInt32();
            if (length < 0 || length > stream.Length - stream.Position)
                throw new InvalidDataException("Invalid window state payload length.");
            byte[] payload = reader.ReadBytes(length);
            if (payload.Length != length)
                throw new EndOfStreamException();
            entries.Add(new RawEntry(provider, id, declaration, type, payload));
        }
        if (stream.Position != stream.Length)
            throw new InvalidDataException("Trailing window state data.");
        return entries;
    }

    internal void Write(IReadOnlyList<WindowState> states)
    {
        IReadOnlyList<RawEntry> previous;
        try
        {
            previous = ReadAll();
        }
        catch (Exception error)
            when (error is InvalidDataException or EndOfStreamException or DecoderFallbackException or FormatException)
        {
            previous = Array.Empty<RawEntry>();
        }
        var owned = previous
            .Where(entry => entry.Provider != "CoreClr")
            .Concat(
                states.Select(state => new RawEntry(
                    "CoreClr",
                    state.Id,
                    state.DeclarationId,
                    state.TypeName,
                    EncodeCoreClrPayload(state)
                ))
            )
            .ToArray();
        if (owned.Length > MaximumWindows)
            throw new InvalidDataException("Too many window state instances.");
        using var bodyStream = new MemoryStream();
        using (var writer = new BinaryWriter(bodyStream, StrictUtf8, leaveOpen: true))
        {
            writer.Write(_projectIdentity);
            writer.Write(owned.Length);
            var ids = new HashSet<string>(StringComparer.Ordinal);
            foreach (var entry in owned)
            {
                ValidateIdentity(entry.Id, entry.DeclarationId, entry.TypeName, entry.Provider);
                if (!ids.Add(entry.Provider + "\0" + entry.Id))
                    throw new InvalidDataException("Duplicate window state instance id.");
                if (entry.Payload.Length > MaximumBytes)
                    throw new InvalidDataException("Window state payload is too large.");
                writer.Write(entry.Provider);
                writer.Write(entry.Id);
                writer.Write(entry.DeclarationId);
                writer.Write(entry.TypeName);
                writer.Write(entry.Payload.Length);
                writer.Write(entry.Payload);
                if (bodyStream.Length > MaximumBytes - 44)
                    throw new InvalidDataException("Window state is too large.");
            }
        }
        byte[] body = bodyStream.ToArray();
        if (body.Length > MaximumBytes - 44)
            throw new InvalidDataException("Window state is too large.");
        Directory.CreateDirectory(Path.GetDirectoryName(_file)!);
        string pending = _file + ".pending";
        using (var stream = new FileStream(pending, FileMode.Create, FileAccess.Write, FileShare.None))
        {
            using (var writer = new BinaryWriter(stream, StrictUtf8, leaveOpen: true))
            {
                writer.Write(Magic);
                writer.Write(Version);
                writer.Write(CodecVersion);
                writer.Write(body.Length);
                writer.Write(body);
                writer.Write(SHA256.HashData(body));
            }
            stream.Flush(flushToDisk: true);
        }
        System.IO.File.Move(pending, _file, overwrite: true);
    }

    private const byte PropertyTitleBit = 1 << 0;
    private const byte PropertyMinSizeBit = 1 << 1;
    private const byte PropertyMaxSizeBit = 1 << 2;
    private const byte PropertyUnsavedBit = 1 << 3;
    private const byte PropertyIntervalBit = 1 << 4;
    private const byte KnownPropertyMask =
        PropertyTitleBit | PropertyMinSizeBit | PropertyMaxSizeBit | PropertyUnsavedBit | PropertyIntervalBit;

    private static byte[] EncodeCoreClrPayload(WindowState state)
    {
        using var stream = new MemoryStream();
        using (var writer = new BinaryWriter(stream, StrictUtf8, leaveOpen: true))
        {
            writer.Write(EntryMagic);
            writer.Write(EntryVersion);
            writer.Write(state.Payload.Length);
            writer.Write(state.Payload);
            if (state.Properties is { HasAny: true } properties)
            {
                ValidateProperties(properties);
                byte mask = 0;
                if (properties.Title is not null)
                    mask |= PropertyTitleBit;
                if (properties.MinSize is not null)
                    mask |= PropertyMinSizeBit;
                if (properties.MaxSize is not null)
                    mask |= PropertyMaxSizeBit;
                if (properties.HasUnsavedChanges is not null)
                    mask |= PropertyUnsavedBit;
                if (properties.UpdateIntervalTicks is not null)
                    mask |= PropertyIntervalBit;
                writer.Write((byte)1);
                writer.Write(mask);
                if (properties.Title is { } title)
                    writer.Write(title);
                if (properties.MinSize is { } minSize)
                {
                    writer.Write(minSize.Width);
                    writer.Write(minSize.Height);
                }
                if (properties.MaxSize is { } maxSize)
                {
                    WriteOptionalFloat(writer, maxSize.Width);
                    WriteOptionalFloat(writer, maxSize.Height);
                }
                if (properties.HasUnsavedChanges is { } unsaved)
                    writer.Write(unsaved ? (byte)1 : (byte)0);
                if (properties.UpdateIntervalTicks is { } intervalTicks)
                    writer.Write(intervalTicks);
            }
            else
            {
                writer.Write((byte)0);
            }
        }
        return stream.ToArray();
    }

    private static (byte[] Payload, WindowProperties? Properties) DecodeCoreClrPayload(byte[] raw)
    {
        using var stream = new MemoryStream(raw, false);
        using var reader = new BinaryReader(stream, StrictUtf8);
        if (raw.Length < 11 || !reader.ReadBytes(4).AsSpan().SequenceEqual(EntryMagic))
            throw new InvalidDataException("Unsupported managed window entry format.");
        ushort version = reader.ReadUInt16();
        if (version != EntryVersion)
            throw new InvalidDataException(
                $"Managed window entry: unsupported version {version}; expected {EntryVersion}."
            );
        int fieldLength = reader.ReadInt32();
        if (fieldLength < 0 || fieldLength > stream.Length - stream.Position)
            throw new InvalidDataException("Invalid managed window field payload length.");
        byte[] fields = reader.ReadBytes(fieldLength);
        if (fields.Length != fieldLength)
            throw new EndOfStreamException();
        byte hasProperties = reader.ReadByte();
        WindowProperties? properties = hasProperties switch
        {
            0 => null,
            1 => ReadProperties(reader),
            _ => throw new InvalidDataException("Invalid managed window properties flag."),
        };
        if (stream.Position != stream.Length)
            throw new InvalidDataException("Trailing managed window entry data.");
        return (fields, properties);
    }

    private static WindowProperties ReadProperties(BinaryReader reader)
    {
        byte mask = reader.ReadByte();
        if (mask == 0 || (mask & ~KnownPropertyMask) != 0)
            throw new InvalidDataException("Invalid managed window property mask.");
        string? title = (mask & PropertyTitleBit) != 0 ? reader.ReadString() : null;
        WindowSize? minSize =
            (mask & PropertyMinSizeBit) != 0 ? new WindowSize(reader.ReadSingle(), reader.ReadSingle()) : null;
        WindowMaxSize? maxSize =
            (mask & PropertyMaxSizeBit) != 0
                ? new WindowMaxSize(ReadOptionalFloat(reader), ReadOptionalFloat(reader))
                : null;
        bool? hasUnsavedChanges = null;
        if ((mask & PropertyUnsavedBit) != 0)
        {
            byte unsaved = reader.ReadByte();
            if (unsaved > 1)
                throw new InvalidDataException("Invalid managed window unsaved flag.");
            hasUnsavedChanges = unsaved == 1;
        }
        long? intervalTicks = (mask & PropertyIntervalBit) != 0 ? reader.ReadInt64() : null;
        var properties = new WindowProperties(title, minSize, maxSize, hasUnsavedChanges, intervalTicks);
        ValidateProperties(properties);
        return properties;
    }

    private static void WriteOptionalFloat(BinaryWriter writer, float? value)
    {
        if (value is { } finite)
        {
            writer.Write((byte)1);
            writer.Write(finite);
        }
        else
        {
            writer.Write((byte)0);
        }
    }

    private static float? ReadOptionalFloat(BinaryReader reader) =>
        reader.ReadByte() switch
        {
            0 => null,
            1 => reader.ReadSingle(),
            _ => throw new InvalidDataException("Invalid managed window optional float flag."),
        };

    private static void ValidateProperties(WindowProperties properties)
    {
        if (properties.Title is { Length: > 4096 })
            throw new InvalidDataException("Invalid managed window title.");
        if (properties.MinSize is { } min && (!float.IsFinite(min.Width) || !float.IsFinite(min.Height)))
            throw new InvalidDataException("Invalid managed window minimum size.");
        if (
            properties.MaxSize is { } max
            && (
                (max.Width is { } maxWidth && !float.IsFinite(maxWidth))
                || (max.Height is { } maxHeight && !float.IsFinite(maxHeight))
            )
        )
            throw new InvalidDataException("Invalid managed window maximum size.");
        if (properties.UpdateIntervalTicks is <= 0)
            throw new InvalidDataException("Invalid managed window update interval.");
    }

    private static void ValidateIdentity(string id, string declaration, string type, string provider)
    {
        if (
            string.IsNullOrWhiteSpace(id)
            || string.IsNullOrWhiteSpace(declaration)
            || string.IsNullOrWhiteSpace(type)
            || id.Length > 4096
            || declaration.Length > 4096
            || type.Length > 4096
        )
            throw new InvalidDataException("Invalid window state identity.");
        if (
            id != declaration
            && (
                !id.StartsWith(declaration + ":", StringComparison.Ordinal)
                || !(
                    provider != "CoreClr"
                        ? ulong.TryParse(id.AsSpan(declaration.Length + 1), out ulong token) && token > 0
                        : Guid.TryParseExact(id.AsSpan(declaration.Length + 1), "N", out _)
                )
            )
        )
            throw new InvalidDataException("Window instance id does not belong to its declaration.");
    }
}
