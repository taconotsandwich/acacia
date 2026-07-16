using System.Runtime.Loader;

namespace Acacia.Engine.Persistence;

public static class PersistenceRegistry
{
    private static readonly object MetadataGate = new();
    private static readonly Dictionary<string, PersistenceTypeSchema> PermanentOptionsSchemas = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, PersistenceTypeSchema> PermanentSaveSchemas = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, PersistenceTypeSchema> GameplayOptionsSchemas = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, PersistenceTypeSchema> GameplaySaveSchemas = new(StringComparer.Ordinal);
    private static readonly HashSet<Action> GameplayResetActions = new();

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

        bool gameplayOwned = IsGameplayOwned<T>();
        OptionsSlot<T>.Entry = new OptionsEntry<T>(typeId, schema, encode, decode, resetField);
        SaveSlot<T>.Entry ??= new SaveEntry<T>(schema, encode, decode);
        if (gameplayOwned)
        {
            RegisterGameplayReset(ClearSlots<T>);
            Options.TrackTypeForPlayExit<T>();
            SaveSystem.TrackTypeForPlayExit<T>();
        }
        lock (MetadataGate)
        {
            Dictionary<string, PersistenceTypeSchema> optionsSchemas = gameplayOwned
                ? GameplayOptionsSchemas
                : PermanentOptionsSchemas;
            Dictionary<string, PersistenceTypeSchema> saveSchemas = gameplayOwned
                ? GameplaySaveSchemas
                : PermanentSaveSchemas;
            optionsSchemas[schema.Name] = schema;
            saveSchemas.TryAdd(schema.Name, schema);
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

        bool gameplayOwned = IsGameplayOwned<T>();
        SaveSlot<T>.Entry = new SaveEntry<T>(schema, encode, decode);
        if (gameplayOwned)
        {
            RegisterGameplayReset(ClearSlots<T>);
            SaveSystem.TrackTypeForPlayExit<T>();
        }
        lock (MetadataGate)
        {
            Dictionary<string, PersistenceTypeSchema> schemas = gameplayOwned
                ? GameplaySaveSchemas
                : PermanentSaveSchemas;
            schemas[schema.Name] = schema;
        }
    }

    public static IReadOnlyList<PersistenceTypeSchema> GetOptionsSchemas()
    {
        lock (MetadataGate)
            return MergeSchemas(PermanentOptionsSchemas, GameplayOptionsSchemas);
    }

    public static IReadOnlyList<PersistenceTypeSchema> GetSaveSchemas()
    {
        lock (MetadataGate)
            return MergeSchemas(PermanentSaveSchemas, GameplaySaveSchemas);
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

    internal static void RegisterGameplayReset(Action reset)
    {
        lock (MetadataGate)
            GameplayResetActions.Add(reset);
    }

    internal static void ResetForPlayExit()
    {
        Action[] resets;
        lock (MetadataGate)
        {
            GameplayOptionsSchemas.Clear();
            GameplaySaveSchemas.Clear();
            resets = GameplayResetActions.ToArray();
            GameplayResetActions.Clear();
        }

        List<Exception>? failures = null;
        List<Action>? failedResets = null;
        foreach (Action reset in resets)
        {
            try
            {
                reset();
            }
            catch (Exception exception)
            {
                (failures ??= new List<Exception>()).Add(exception);
                (failedResets ??= new List<Action>()).Add(reset);
            }
        }
        if (failedResets is not null)
        {
            lock (MetadataGate)
            {
                foreach (Action reset in failedResets)
                    GameplayResetActions.Add(reset);
            }
        }
        if (failures is not null)
            throw new AggregateException("Persistence play-exit reset failed.", failures);
    }

    private static void ClearSlots<T>() where T : class, new()
    {
        OptionsSlot<T>.Entry = null;
        SaveSlot<T>.Entry = null;
    }

    private static bool IsGameplayOwned<T>()
    {
        AssemblyLoadContext? owner = AssemblyLoadContext.GetLoadContext(typeof(T).Assembly);
        return owner?.IsCollectible == true;
    }

    private static PersistenceTypeSchema[] MergeSchemas(
        Dictionary<string, PersistenceTypeSchema> permanent,
        Dictionary<string, PersistenceTypeSchema> gameplay)
    {
        var merged = new Dictionary<string, PersistenceTypeSchema>(permanent, StringComparer.Ordinal);
        foreach ((string name, PersistenceTypeSchema schema) in gameplay)
            merged[name] = schema;
        return merged.Values.OrderBy(static schema => schema.Name, StringComparer.Ordinal).ToArray();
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
