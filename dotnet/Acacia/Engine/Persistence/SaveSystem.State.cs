using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Engine.Persistence;

public static partial class SaveSystem
{
    internal const int SaveSchemaV1 = 1;

    private interface IAutoSaveRunner
    {
        int SlotIndex { get; }
        float IntervalSeconds { get; }
        void StartWrite(SemaphoreSlim slotGate);
    }

    private sealed class AutoSaveRunner<T> : IAutoSaveRunner where T : class, new()
    {
        private readonly AutoSaveConfig<T> _config;

        public AutoSaveRunner(AutoSaveConfig<T> config)
        {
            _config = config;
        }

        public int SlotIndex => _config.SlotIndex;
        public float IntervalSeconds => _config.IntervalSeconds;

        public void StartWrite(SemaphoreSlim slotGate)
        {
            T data = _config.DataFactory();
            ArgumentNullException.ThrowIfNull(data);
            SaveMetadata? metadata = _config.MetadataFactory?.Invoke();
            var descriptor = DescriptorFor<T>();
            byte[] encoded = descriptor.Codec.Encode(data);
            NativeSaveOperation operation = StartWriteNativeOperation(
                _config.SlotIndex,
                encoded,
                metadata,
                () => slotGate.Release());
            operation.ObserveFaults();
        }
    }

    private sealed class SaveDescriptor<T> where T : class, new()
    {
        public SaveDescriptor(PersistenceRegistry.SaveEntry<T> codec)
        {
            Codec = codec;
        }

        public PersistenceRegistry.SaveEntry<T> Codec { get; }
    }

    private static class SaveSlot<T> where T : class, new()
    {
        internal static SaveDescriptor<T>? Descriptor;
    }

    private sealed class NativeMetadata : IDisposable
    {
        private readonly List<IntPtr> _allocatedStrings = new();

        public NativeMetadata(IReadOnlyDictionary<string, string>? metadata)
        {
            if (metadata is null || metadata.Count == 0)
            {
                Keys = IntPtr.Zero;
                Values = IntPtr.Zero;
                Count = 0;
                return;
            }

            Count = (uint)metadata.Count;
            Keys = Marshal.AllocCoTaskMem(IntPtr.Size * metadata.Count);
            Values = Marshal.AllocCoTaskMem(IntPtr.Size * metadata.Count);

            int index = 0;
            foreach (var pair in metadata)
            {
                IntPtr key = Marshal.StringToCoTaskMemUTF8(pair.Key);
                IntPtr value = Marshal.StringToCoTaskMemUTF8(pair.Value);
                _allocatedStrings.Add(key);
                _allocatedStrings.Add(value);

                Marshal.WriteIntPtr(Keys, index * IntPtr.Size, key);
                Marshal.WriteIntPtr(Values, index * IntPtr.Size, value);
                index++;
            }
        }

        public IntPtr Keys { get; }
        public IntPtr Values { get; }
        public uint Count { get; }

        public void Dispose()
        {
            foreach (IntPtr ptr in _allocatedStrings)
                Marshal.FreeCoTaskMem(ptr);
            if (Keys != IntPtr.Zero)
                Marshal.FreeCoTaskMem(Keys);
            if (Values != IntPtr.Zero)
                Marshal.FreeCoTaskMem(Values);
        }
    }

    private sealed class NativeSaveSlotInfo
    {
        [JsonPropertyName("slot_index")]
        public uint SlotIndex { get; set; }

        [JsonPropertyName("schema_version")]
        public uint SchemaVersion { get; set; }

        [JsonPropertyName("timestamp_unix_seconds")]
        public long TimestampUnixSeconds { get; set; }

        [JsonPropertyName("playtime_seconds")]
        public double? PlaytimeSeconds { get; set; }

        [JsonPropertyName("thumbnail_path")]
        public string? ThumbnailPath { get; set; }

        [JsonPropertyName("metadata")]
        public Dictionary<string, string>? Metadata { get; set; }

        public SaveSlotInfo ToPublic()
        {
            RequireSaveSchemaV1(SchemaVersion);
            if (PlaytimeSeconds.HasValue &&
                (!double.IsFinite(PlaytimeSeconds.Value) ||
                 PlaytimeSeconds.Value < 0.0 ||
                 PlaytimeSeconds.Value > float.MaxValue))
            {
                throw new InvalidDataException("Save slot playtime must be finite and non-negative.");
            }
            if (ThumbnailPath is not null)
                RuntimeReferenceGuards.RequireName(ThumbnailPath, nameof(ThumbnailPath));
            var metadata = new Dictionary<string, string>(StringComparer.Ordinal);
            if (Metadata is not null)
            {
                foreach (var pair in Metadata)
                {
                    RuntimeReferenceGuards.RequireName(pair.Key, nameof(pair.Key));
                    ArgumentNullException.ThrowIfNull(pair.Value);
                    metadata[pair.Key] = pair.Value;
                }
            }
            var timestamp = DateTimeOffset
                .FromUnixTimeSeconds(TimestampUnixSeconds)
                .UtcDateTime;
            return new SaveSlotInfo(
                checked((int)SlotIndex),
                timestamp,
                checked((int)SchemaVersion),
                PlaytimeSeconds.HasValue ? (float)PlaytimeSeconds.Value : null,
                ThumbnailPath,
                metadata);
        }
    }

    private static bool ReadNativeBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException($"{name} returned invalid boolean byte {value}.");
        return value != 0;
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(global::Acacia.Engine.NativeErrors.Describe(message, status));
    }

    private static bool IsStorageStatusException(Exception ex)
    {
        return ex is InvalidOperationException
            or IOException
            or InvalidDataException
            or JsonException
            or NotSupportedException
            or UnauthorizedAccessException;
    }
}
