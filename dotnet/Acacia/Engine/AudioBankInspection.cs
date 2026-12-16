namespace Acacia.Engine;

internal sealed record AudioBankInspection(
    ulong Id,
    string Name,
    bool Pinned,
    int AssetCount,
    uint ResidencyLeases,
    bool Unloading
);
