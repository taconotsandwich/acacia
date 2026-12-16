using Acacia.Engine.CompilerServices;
using Acacia.Engine.Persistence;

namespace Acacia.Editor.Persistence;

public static class SaveBrowser
{
    public static IReadOnlyList<PersistenceTypeSchema> GetSaveTypes()
    {
        return PersistenceRegistry.GetSaveSchemas();
    }

    public static async ValueTask<IReadOnlyList<SaveBrowserEntry>> ListSlotsAsync(
        CancellationToken cancellationToken = default
    )
    {
        IReadOnlyList<SaveSlotInfo> slots = await SaveSystem.ListSlotsAsync(cancellationToken).ConfigureAwait(false);
        var entries = new SaveBrowserEntry[slots.Count];
        for (int i = 0; i < slots.Count; i++)
            entries[i] = new SaveBrowserEntry(slots[i], slots[i].CustomMetadata.Count > 0);
        return entries;
    }

    public static ValueTask<SaveReadResult<T>> InspectAsync<T>(
        int slotIndex,
        CancellationToken cancellationToken = default
    )
        where T : class, new()
    {
        return SaveSystem.ReadAsync<T>(slotIndex, cancellationToken);
    }

    public static ValueTask DeleteSlotAsync(int slotIndex, CancellationToken cancellationToken = default)
    {
        return SaveSystem.DeleteSlotAsync(slotIndex, cancellationToken);
    }
}
