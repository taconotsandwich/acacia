using Acacia.Engine.Persistence;

namespace Acacia.Editor.Persistence;

public sealed record SaveBrowserEntry(
    SaveSlotInfo Slot,
    bool HasMetadata);
