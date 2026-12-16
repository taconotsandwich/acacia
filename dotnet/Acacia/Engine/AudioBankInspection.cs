namespace Acacia.Engine;

public sealed record AudioBankInspection(
    ulong Id,
    string Name,
    bool Pinned,
    int AssetCount,
    uint ResidencyLeases,
    bool Unloading
);
