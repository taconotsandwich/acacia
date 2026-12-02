using System.Buffers;
using System.Runtime.InteropServices;
using System.Text.Json;

namespace Acacia.Engine;

public static partial class PlayModeRuntime
{
    private const int FfiMetricsSnapshotLimit = 16 * 1024 * 1024;
    [ThreadStatic] private static byte[]? s_ffiMetricsSnapshot;

    /// <summary>Copies one bounded FFI call metrics snapshot; no script callback runs.</summary>
    [UnmanagedCallersOnly]
    public static int ReadFfiMetrics(nint destination, int capacity, int reset) =>
        InvokeReadFfiMetrics(destination, capacity, reset != 0);

    /// <summary>Toggles managed FFI call metric collection without invoking scripts.</summary>
    [UnmanagedCallersOnly]
    public static int SetFfiMetricsEnabled(int enabled) =>
        InvokeSetFfiMetricsEnabled(enabled != 0);

    /// <summary>Clears accumulated managed FFI call counters.</summary>
    [UnmanagedCallersOnly]
    public static int ResetFfiMetrics() => InvokeResetFfiMetrics();

    internal static int InvokeSetFfiMetricsEnabled(bool enabled)
    {
        try
        {
            FfiCallProfiler.SetEnabled(enabled);
            return 0;
        }
        catch
        {
            return -1;
        }
    }

    internal static int InvokeResetFfiMetrics()
    {
        try
        {
            FfiCallProfiler.Reset();
            return 0;
        }
        catch
        {
            return -1;
        }
    }

    internal static unsafe int InvokeReadFfiMetrics(nint destination, int capacity, bool reset)
    {
        try
        {
            if (capacity < 0)
                throw new ArgumentOutOfRangeException(nameof(capacity));
            if (destination == 0)
            {
                if (capacity != 0)
                    throw new ArgumentException("A null destination requires zero capacity.");
                s_ffiMetricsSnapshot = null;
                var buffer = new ArrayBufferWriter<byte>();
                IReadOnlyList<FfiCallMetric> metrics = FfiCallProfiler.Capture(reset);
                using (var writer = new Utf8JsonWriter(buffer))
                {
                    writer.WriteStartObject();
                    writer.WriteBoolean("available", true);
                    writer.WriteBoolean("enabled", FfiCallProfiler.Enabled);
                    writer.WriteStartArray("metrics");
                    foreach (FfiCallMetric metric in metrics)
                    {
                        writer.WriteStartObject();
                        writer.WriteString("group", metric.Group);
                        writer.WriteString("mode", metric.Mode.ToString());
                        writer.WriteString("name", metric.Name);
                        writer.WriteNumber("count", metric.Count);
                        writer.WriteNumber("totalUs", metric.TotalTime.TotalMicroseconds);
                        writer.WriteNumber("maxUs", metric.MaxTime.TotalMicroseconds);
                        writer.WriteEndObject();
                        if (writer.BytesCommitted + writer.BytesPending > FfiMetricsSnapshotLimit)
                            throw new InvalidOperationException("FFI metrics snapshot is too large.");
                    }
                    writer.WriteEndArray();
                    writer.WriteEndObject();
                }
                if (buffer.WrittenCount > FfiMetricsSnapshotLimit)
                    throw new InvalidOperationException("FFI metrics snapshot is too large.");
                s_ffiMetricsSnapshot = buffer.WrittenSpan.ToArray();
                return s_ffiMetricsSnapshot.Length;
            }
            byte[] snapshot = s_ffiMetricsSnapshot ?? throw new InvalidOperationException("No FFI metrics snapshot.");
            if (capacity < snapshot.Length)
                return snapshot.Length;
            snapshot.AsSpan().CopyTo(new Span<byte>((void*)destination, snapshot.Length));
            s_ffiMetricsSnapshot = null;
            return snapshot.Length;
        }
        catch
        {
            s_ffiMetricsSnapshot = null;
            return -1;
        }
    }
}
