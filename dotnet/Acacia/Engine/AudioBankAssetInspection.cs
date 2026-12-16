namespace Acacia.Engine;

public sealed record AudioBankAssetInspection(
    ulong Bank,
    AssetId Id,
    string Name,
    AudioBankAssetKind Kind,
    string Reference
);
