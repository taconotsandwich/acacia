using System.Security.Cryptography;
using System.Text;
using Acacia.Engine;
using WindowState = Acacia.Editor.EditorPluginBootstrap.EditorWindowState;

namespace Acacia.Editor;

internal sealed class EditorWindowStateStore
{
    private static ReadOnlySpan<byte> Magic => "AEWS"u8;
    internal const ushort Version = 0;
    internal const ushort CodecVersion = 0;
    private const int MaximumBytes = 16 * 1024 * 1024;
    private const int MaximumWindows = 4096;
    private static readonly Encoding StrictUtf8 = RuntimeReferenceGuards.StrictUtf8;
    private readonly string _projectIdentity;
    private readonly string _file;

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
        ReadAll().Where(entry => entry.Provider == "CoreClr").Select(entry => entry.State).ToArray();

    private IReadOnlyList<(string Provider, WindowState State)> ReadAll()
    {
        FileStream stream;
        try
        {
            stream = System.IO.File.OpenRead(_file);
        }
        catch (FileNotFoundException)
        {
            return Array.Empty<(string, WindowState)>();
        }
        catch (DirectoryNotFoundException)
        {
            return Array.Empty<(string, WindowState)>();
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

    private IReadOnlyList<(string Provider, WindowState State)> ReadBody(byte[] body)
    {
        using var stream = new MemoryStream(body, false);
        using var reader = new BinaryReader(stream, StrictUtf8);
        if (!string.Equals(reader.ReadString(), _projectIdentity, StringComparison.Ordinal))
            throw new InvalidDataException("Window state belongs to another project.");
        int count = reader.ReadInt32();
        if (count < 0 || count > MaximumWindows)
            throw new InvalidDataException("Invalid window state instance count.");
        var states = new List<(string Provider, WindowState State)>(count);
        var ids = new HashSet<string>(StringComparer.Ordinal);
        for (int index = 0; index < count; index++)
        {
            string provider = reader.ReadString();
            if (provider is not ("CoreClr" or "Rust" or "Linked"))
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
            states.Add((provider, new WindowState(id, declaration, type, payload)));
        }
        if (stream.Position != stream.Length)
            throw new InvalidDataException("Trailing window state data.");
        return states;
    }

    internal void Write(IReadOnlyList<WindowState> states)
    {
        IReadOnlyList<(string Provider, WindowState State)> previous;
        try
        {
            previous = ReadAll();
        }
        catch (Exception error)
            when (error is InvalidDataException or EndOfStreamException or DecoderFallbackException or FormatException)
        {
            previous = Array.Empty<(string, WindowState)>();
        }
        var owned = previous
            .Where(entry => entry.Provider != "CoreClr")
            .Concat(states.Select(state => (Provider: "CoreClr", State: state)))
            .ToArray();
        if (owned.Length > MaximumWindows)
            throw new InvalidDataException("Too many window state instances.");
        using var bodyStream = new MemoryStream();
        using (var writer = new BinaryWriter(bodyStream, StrictUtf8, leaveOpen: true))
        {
            writer.Write(_projectIdentity);
            writer.Write(owned.Length);
            var ids = new HashSet<string>(StringComparer.Ordinal);
            foreach (var (provider, state) in owned)
            {
                ValidateIdentity(state.Id, state.DeclarationId, state.TypeName, provider);
                if (!ids.Add(provider + "\0" + state.Id))
                    throw new InvalidDataException("Duplicate window state instance id.");
                if (state.Payload.Length > MaximumBytes)
                    throw new InvalidDataException("Window state payload is too large.");
                writer.Write(provider);
                writer.Write(state.Id);
                writer.Write(state.DeclarationId);
                writer.Write(state.TypeName);
                writer.Write(state.Payload.Length);
                writer.Write(state.Payload);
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
