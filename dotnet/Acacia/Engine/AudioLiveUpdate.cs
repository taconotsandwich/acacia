using System.Text.Json;

namespace Acacia.Engine;

/// <summary>Transport-independent request dispatcher for the current audio world. Call on the control thread.</summary>
public sealed class AudioLiveSession : IDisposable
{
    private ulong _handle;
    public unsafe AudioLiveSession(string token)
    {
        AudioLiveCodec.Token(token);
        byte[] bytes = System.Text.Encoding.ASCII.GetBytes(token);
        ulong handle;
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_live_session_create((IntPtr)data, (uint)bytes.Length, (IntPtr)(&handle)), "Live-update session creation failed");
        _handle = handle;
    }
    public AudioLiveResponse Process(AudioLiveRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        return AudioLiveResponse.FromJson(Process(request.ToJson()));
    }
    public unsafe byte[] Process(ReadOnlySpan<byte> request)
    {
        ObjectDisposedException.ThrowIf(_handle == 0, this);
        if (request.IsEmpty || request.Length > AudioLiveRequest.MaximumBytes) throw new ArgumentException("Invalid live-update request size.", nameof(request));
        fixed (byte* data = request)
            AudioInterop.Check(NativeMethods.acacia_audio_live_session_process(_handle, (IntPtr)data, (uint)request.Length), "Live-update request failed");
        return AudioLiveBytes.Read(_handle, NativeMethods.acacia_audio_live_session_read);
    }
    public void Dispose()
    {
        ulong handle = _handle; _handle = 0;
        if (handle != 0) AudioInterop.Check(NativeMethods.acacia_audio_live_release(handle), "Live-update release failed");
    }
}

public sealed record AudioLiveUpdateOptions
{
    /// <summary>Numeric IP and port. The default chooses a free loopback port.</summary>
    public string Address { get; init; } = "127.0.0.1:0";
    public string Token { get; init; } = Guid.NewGuid().ToString();
    public uint MaxClients { get; init; } = 4;
    public uint MaxRequestsPerPoll { get; init; } = 8;
    public uint MaxIoBytesPerPoll { get; init; } = 256 * 1024;
    public ulong IdleTimeoutMs { get; init; } = 15_000;
    public override string ToString() => $"AudioLiveUpdateOptions {{ Address = {Address} }}";

    internal byte[] ToJson()
    {
        AudioLiveCodec.Token(Token);
        if (!System.Net.IPEndPoint.TryParse(Address, out var endpoint)) throw new ArgumentException("Expected an IP endpoint.", nameof(Address));
        if (MaxClients is < 1 or > 16) throw new ArgumentOutOfRangeException(nameof(MaxClients));
        if (MaxRequestsPerPoll is < 1 or > 64) throw new ArgumentOutOfRangeException(nameof(MaxRequestsPerPoll));
        if (MaxIoBytesPerPoll is < 1024 or > 4 * 1024 * 1024) throw new ArgumentOutOfRangeException(nameof(MaxIoBytesPerPoll));
        if (IdleTimeoutMs is < 1 or > 120_000) throw new ArgumentOutOfRangeException(nameof(IdleTimeoutMs));
        using var stream = new MemoryStream();
        using (var w = new Utf8JsonWriter(stream)) {
            w.WriteStartObject(); w.WriteString("address", endpoint.ToString()); w.WriteString("token", Token);
            w.WriteNumber("max_clients", MaxClients); w.WriteNumber("max_requests_per_poll", MaxRequestsPerPoll);
            w.WriteNumber("max_io_bytes_per_poll", MaxIoBytesPerPoll); w.WriteNumber("idle_timeout_ms", IdleTimeoutMs); w.WriteEndObject();
        }
        return stream.ToArray();
    }
}

public sealed record AudioLiveUpdateStatus(string Address, uint Clients, ulong Requests, ulong BytesRead, ulong BytesWritten, ulong RejectedFrames);

/// <summary>Opt-in TCP server. Poll on the audio control thread; Dispose closes the listener and clients.
/// Each frame is a little-endian uint32 length followed by UTF-8 JSON. Web hosts can use AudioLiveSession with their own transport.</summary>
public sealed class AudioLiveUpdate : IDisposable
{
    private ulong _handle;
    private AudioLiveUpdate(ulong handle) { _handle = handle; }
    public static unsafe AudioLiveUpdate Bind(AudioLiveUpdateOptions options)
    {
        ArgumentNullException.ThrowIfNull(options);
        byte[] bytes = options.ToJson(); ulong handle;
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_live_bind((IntPtr)data, (uint)bytes.Length, (IntPtr)(&handle)), "Live-update bind failed");
        return new(handle);
    }
    public AudioLiveUpdateStatus Poll()
    {
        ObjectDisposedException.ThrowIf(_handle == 0, this);
        AudioInterop.Check(NativeMethods.acacia_audio_live_poll(_handle), "Live-update poll failed");
        return Status;
    }
    public AudioLiveUpdateStatus Status
    {
        get
        {
            ObjectDisposedException.ThrowIf(_handle == 0, this);
            using var document = JsonDocument.Parse(AudioLiveBytes.Read(_handle, NativeMethods.acacia_audio_live_status));
            var root = document.RootElement;
            return new(root.GetProperty("address").GetString() ?? throw new JsonException("Missing live-update address."),
                root.GetProperty("clients").GetUInt32(), root.GetProperty("requests").GetUInt64(),
                root.GetProperty("bytes_read").GetUInt64(), root.GetProperty("bytes_written").GetUInt64(), root.GetProperty("rejected_frames").GetUInt64());
        }
    }
    public void Dispose()
    {
        ulong handle = _handle; _handle = 0;
        if (handle != 0) AudioInterop.Check(NativeMethods.acacia_audio_live_release(handle), "Live-update release failed");
    }
}

internal static class AudioLiveBytes
{
    internal static unsafe byte[] Read(ulong handle, Func<ulong, IntPtr, uint, int> read)
    {
        int length = read(handle, IntPtr.Zero, 0);
        if (length is <= 0 or > 16 * 1024 * 1024) throw new InvalidOperationException(NativeErrors.Describe("Live-update response unavailable"));
        byte[] bytes = new byte[length];
        fixed (byte* data = bytes)
            if (read(handle, (IntPtr)data, (uint)length) != length) throw new InvalidOperationException("Live-update response changed while reading.");
        return bytes;
    }
}
