namespace Acacia.Engine.Persistence;

public static class PersistenceRegistry
{
    private static readonly object MetadataGate = new();
    private static readonly Dictionary<string, PersistenceTypeSchema> OptionsSchemas = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, PersistenceTypeSchema> SaveSchemas = new(StringComparer.Ordinal);

    public delegate byte[] EncodeDelegate<T>(T value) where T : class, new();
    public delegate T DecodeDelegate<T>(ReadOnlySpan<byte> bytes) where T : class, new();
    public delegate void ResetFieldDelegate<T>(T target, string fieldName) where T : class, new();

    public static void RegisterOptions<T>(
        uint typeId,
        PersistenceTypeSchema schema,
        EncodeDelegate<T> encode,
        DecodeDelegate<T> decode,
        ResetFieldDelegate<T> resetField)
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(schema);
        ArgumentNullException.ThrowIfNull(encode);
        ArgumentNullException.ThrowIfNull(decode);
        ArgumentNullException.ThrowIfNull(resetField);

        OptionsSlot<T>.Entry = new OptionsEntry<T>(typeId, schema, encode, decode, resetField);
        SaveSlot<T>.Entry ??= new SaveEntry<T>(schema, encode, decode);
        lock (MetadataGate)
        {
            OptionsSchemas[schema.Name] = schema;
            SaveSchemas.TryAdd(schema.Name, schema);
        }
    }

    public static void RegisterSave<T>(
        PersistenceTypeSchema schema,
        EncodeDelegate<T> encode,
        DecodeDelegate<T> decode)
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(schema);
        ArgumentNullException.ThrowIfNull(encode);
        ArgumentNullException.ThrowIfNull(decode);

        SaveSlot<T>.Entry = new SaveEntry<T>(schema, encode, decode);
        lock (MetadataGate)
            SaveSchemas[schema.Name] = schema;
    }

    public static IReadOnlyList<PersistenceTypeSchema> GetOptionsSchemas()
    {
        lock (MetadataGate)
            return OptionsSchemas.Values.OrderBy(static schema => schema.Name, StringComparer.Ordinal).ToArray();
    }

    public static IReadOnlyList<PersistenceTypeSchema> GetSaveSchemas()
    {
        lock (MetadataGate)
            return SaveSchemas.Values.OrderBy(static schema => schema.Name, StringComparer.Ordinal).ToArray();
    }

    internal static OptionsEntry<T> GetOptions<T>() where T : class, new()
    {
        return OptionsSlot<T>.Entry
            ?? throw new InvalidOperationException(
                "Persistence options type is not registered. Mark it [Options] and rebuild with Acacia.SourceGenerator.");
    }

    internal static SaveEntry<T> GetSave<T>() where T : class, new()
    {
        return SaveSlot<T>.Entry
            ?? throw new InvalidOperationException(
                "Save type is not registered. Use it through SaveSystem.Register<T>, WriteAsync<T>, ReadAsync<T>, or ConfigureAutoSave<T> and rebuild with Acacia.SourceGenerator.");
    }

    internal sealed class OptionsEntry<T> where T : class, new()
    {
        public OptionsEntry(
            uint typeId,
            PersistenceTypeSchema schema,
            EncodeDelegate<T> encode,
            DecodeDelegate<T> decode,
            ResetFieldDelegate<T> resetField)
        {
            TypeId = typeId;
            Schema = schema;
            Encode = encode;
            Decode = decode;
            ResetField = resetField;
        }

        public uint TypeId { get; }
        public PersistenceTypeSchema Schema { get; }
        public EncodeDelegate<T> Encode { get; }
        public DecodeDelegate<T> Decode { get; }
        public ResetFieldDelegate<T> ResetField { get; }
    }

    internal sealed class SaveEntry<T> where T : class, new()
    {
        public SaveEntry(
            PersistenceTypeSchema schema,
            EncodeDelegate<T> encode,
            DecodeDelegate<T> decode)
        {
            Schema = schema;
            Encode = encode;
            Decode = decode;
        }

        public PersistenceTypeSchema Schema { get; }
        public EncodeDelegate<T> Encode { get; }
        public DecodeDelegate<T> Decode { get; }
    }

    private static class OptionsSlot<T> where T : class, new()
    {
        internal static OptionsEntry<T>? Entry;
    }

    private static class SaveSlot<T> where T : class, new()
    {
        internal static SaveEntry<T>? Entry;
    }
}
