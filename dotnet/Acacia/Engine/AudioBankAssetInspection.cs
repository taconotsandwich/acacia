using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed record AudioBankAssetInspection(
    ulong Bank,
    AssetId Id,
    string Name,
    AudioBankAssetKind Kind,
    string Reference
);
