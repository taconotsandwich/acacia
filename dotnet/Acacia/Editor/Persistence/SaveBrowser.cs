using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Persistence;

namespace Acacia.Editor.Persistence;

public static class SaveBrowser
{
    public static IReadOnlyList<PersistedType> GetSaveTypes()
    {
        return PersistenceRegistry.GetSaveSchemas().Select(PersistedType.From).ToArray();
    }

    public static AcaciaAwaitable<IReadOnlyList<SaveBrowserEntry>> ListSlotsAsync(
        CancellationToken cancellationToken = default
    )
    {
        return SaveSystem.ListSlotsAsync(ToEntries, cancellationToken);
    }

    public static AcaciaAwaitable<SaveReadResult<T>?> InspectAsync<T>(
        string slot,
        CancellationToken cancellationToken = default
    )
        where T : class, new()
    {
        return SaveSystem.ReadAsync<T>(slot, cancellationToken);
    }

    public static AcaciaAwaitable DeleteSlotAsync(string slot, CancellationToken cancellationToken = default)
    {
        return SaveSystem.DeleteSlotAsync(slot, cancellationToken);
    }

    private static IReadOnlyList<SaveBrowserEntry> ToEntries(IReadOnlyList<SaveSlotInfo> slots)
    {
        var entries = new SaveBrowserEntry[slots.Count];
        for (int i = 0; i < slots.Count; i++)
            entries[i] = new SaveBrowserEntry(slots[i], slots[i].CustomMetadata.Count > 0);
        return entries;
    }
}
