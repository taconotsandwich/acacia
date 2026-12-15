using Acacia.Engine.Persistence;

namespace Acacia.Editor.Persistence;

public sealed record OptionsSection(
    PersistenceTypeSchema Schema,
    bool IsRegistered);

public sealed record SaveBrowserEntry(
    SaveSlotInfo Slot,
    bool HasMetadata);

public static class OptionsProjectSettings
{
    public static IReadOnlyList<OptionsSection> GetSections()
    {
        return PersistenceRegistry
            .GetOptionsSchemas()
            .Select(static schema => new OptionsSection(schema, IsRegistered: true))
            .ToArray();
    }

    public static T Get<T>() where T : class, new()
    {
        return Options.Get<T>();
    }

    public static void Save<T>() where T : class, new()
    {
        Options.Save<T>();
    }

    public static void Reset<T>() where T : class, new()
    {
        Options.Reset<T>();
    }

    public static void Reset<T>(string fieldName) where T : class, new()
    {
        Options.Reset<T>(fieldName);
    }
}

public static class SaveBrowser
{
    public static IReadOnlyList<PersistenceTypeSchema> GetSaveTypes()
    {
        return PersistenceRegistry.GetSaveSchemas();
    }

    public static async ValueTask<IReadOnlyList<SaveBrowserEntry>> ListSlotsAsync(
        CancellationToken cancellationToken = default)
    {
        IReadOnlyList<SaveSlotInfo> slots =
            await SaveSystem.ListSlotsAsync(cancellationToken).ConfigureAwait(false);
        var entries = new SaveBrowserEntry[slots.Count];
        for (int i = 0; i < slots.Count; i++)
            entries[i] = new SaveBrowserEntry(slots[i], slots[i].CustomMetadata.Count > 0);
        return entries;
    }

    public static ValueTask<SaveReadResult<T>> InspectAsync<T>(
        int slotIndex,
        CancellationToken cancellationToken = default)
        where T : class, new()
    {
        return SaveSystem.ReadAsync<T>(slotIndex, cancellationToken);
    }

    public static ValueTask DeleteSlotAsync(
        int slotIndex,
        CancellationToken cancellationToken = default)
    {
        return SaveSystem.DeleteSlotAsync(slotIndex, cancellationToken);
    }
}
