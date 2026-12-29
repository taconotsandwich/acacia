using System.Diagnostics.CodeAnalysis;

namespace Acacia.Engine;

internal interface IAssetLoader<T>
    where T : Asset
{
    AssetHandle<T> Load(AssetRef<T> asset);
    bool TryGetLoaded(AssetRef<T> asset, [NotNullWhen(true)] out AssetHandle<T>? handle);
}
