using System.Buffers;
using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Engine.Input;

namespace Acacia.Engine.CompilerServices;

public static partial class PlayModeRuntime
{
    private const int InputSnapshotLimit = 16 * 1024 * 1024;

    [ThreadStatic]
    private static byte[]? _inputSnapshot;

    /// <summary>Copies one bounded diagnostic snapshot; no script callback runs.</summary>
    [UnmanagedCallersOnly]
    public static int ReadInputHandlers(nint destination, int capacity) =>
        InvokeReadInputHandlers(destination, capacity);

    internal static unsafe int InvokeReadInputHandlers(nint destination, int capacity)
    {
        try
        {
            if (capacity < 0)
                throw new ArgumentOutOfRangeException(nameof(capacity));
            if (destination == 0)
            {
                if (capacity != 0)
                    throw new ArgumentException("A null destination requires zero capacity.");
                _inputSnapshot = null;
                var buffer = new ArrayBufferWriter<byte>();
                using (var writer = new Utf8JsonWriter(buffer))
                {
                    writer.WriteStartArray();
                    foreach (InputHandlerInfo handler in Input.Input.GetHandlers())
                    {
                        writer.WriteStartObject();
                        writer.WriteNumber("user_index", handler.UserIndex);
                        writer.WriteNumber("action_id", handler.ActionId.Value);
                        writer.WriteString("event", handler.Event);
                        writer.WriteString("owner", handler.Owner);
                        writer.WriteNumber("execution_order", handler.ExecutionOrder);
                        writer.WriteString("method", handler.Method);
                        writer.WriteBoolean("enabled", handler.Enabled);
                        writer.WriteEndObject();
                        if (writer.BytesCommitted + writer.BytesPending > InputSnapshotLimit)
                            throw new InvalidOperationException("Input handler snapshot is too large.");
                    }
                    writer.WriteEndArray();
                }
                if (buffer.WrittenCount > InputSnapshotLimit)
                    throw new InvalidOperationException("Input handler snapshot is too large.");
                _inputSnapshot = buffer.WrittenSpan.ToArray();
                return _inputSnapshot.Length;
            }
            byte[] snapshot = _inputSnapshot ?? throw new InvalidOperationException("No input snapshot was requested.");
            if (capacity < snapshot.Length)
                return snapshot.Length;
            snapshot.AsSpan().CopyTo(new Span<byte>((void*)destination, snapshot.Length));
            _inputSnapshot = null;
            return snapshot.Length;
        }
        catch
        {
            _inputSnapshot = null;
            return -1;
        }
    }
}
