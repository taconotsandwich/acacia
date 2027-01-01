using System.ComponentModel;
using System.Runtime.Loader;
using Acacia.Engine.Persistence;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class PersistenceRegistry
{
    private static readonly object MetadataGate = new();
    private static readonly Dictionary<string, PersistenceTypeSchema> PermanentOptionsSchemas = new(
        StringComparer.Ordinal
    );
    private static readonly Dictionary<string, PersistenceTypeSchema> PermanentSaveSchemas = new(
        StringComparer.Ordinal
    );
    private static readonly Dictionary<string, PersistenceTypeSchema> GameplayOptionsSchemas = new(
        StringComparer.Ordinal
    );
    private static readonly Dictionary<string, PersistenceTypeSchema> GameplaySaveSchemas = new(StringComparer.Ordinal);
    private static readonly HashSet<Action> GameplayResetActions = new();

    public static void RegisterOptions<T>(ulong typeId, PersistenceTypeSchema schema)
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(schema);

        bool gameplayOwned = IsGameplayOwned<T>();
        OptionsSlot<T>.TypeId = typeId;
        SaveSlot<T>.Schema ??= schema;
        if (gameplayOwned)
        {
            RegisterGameplayReset(ClearSlots<T>);
            RegisterGameplayReset(() => Options.ClearListeners(typeId));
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

    public static void RegisterSave<T>(PersistenceTypeSchema schema)
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(schema);

        bool gameplayOwned = IsGameplayOwned<T>();
        SaveSlot<T>.Schema = schema;
        if (gameplayOwned)
            RegisterGameplayReset(ClearSlots<T>);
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

    internal static ulong GetOptionsTypeId<T>()
        where T : class, new()
    {
        return OptionsSlot<T>.TypeId
            ?? throw new PersistenceException(
                PersistenceError.NotRegistered,
                "Persistence options type is not registered. Mark it [Options] and rebuild with Acacia.SourceGenerator."
            );
    }

    internal static PersistenceTypeSchema GetSave<T>()
        where T : class, new()
    {
        return SaveSlot<T>.Schema
            ?? throw new PersistenceException(
                PersistenceError.NotRegistered,
                "Save type is not registered. Use it through SaveSystem.Register<T>, WriteAsync<T>, ReadAsync<T>, or "
                    + "ConfigureAutoSave<T> and rebuild with Acacia.SourceGenerator."
            );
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

    private static void ClearSlots<T>()
        where T : class, new()
    {
        OptionsSlot<T>.TypeId = null;
        SaveSlot<T>.Schema = null;
    }

    private static bool IsGameplayOwned<T>()
    {
        AssemblyLoadContext? owner = AssemblyLoadContext.GetLoadContext(typeof(T).Assembly);
        return owner?.IsCollectible == true;
    }

    private static PersistenceTypeSchema[] MergeSchemas(
        Dictionary<string, PersistenceTypeSchema> permanent,
        Dictionary<string, PersistenceTypeSchema> gameplay
    )
    {
        var merged = new Dictionary<string, PersistenceTypeSchema>(permanent, StringComparer.Ordinal);
        foreach ((string name, PersistenceTypeSchema schema) in gameplay)
            merged[name] = schema;
        return merged.Values.OrderBy(static schema => schema.Name, StringComparer.Ordinal).ToArray();
    }

    private static class OptionsSlot<T>
        where T : class, new()
    {
        internal static ulong? TypeId;
    }

    private static class SaveSlot<T>
        where T : class, new()
    {
        internal static PersistenceTypeSchema? Schema;
    }
}
