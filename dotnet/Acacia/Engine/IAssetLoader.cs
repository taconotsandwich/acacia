namespace Acacia.Engine;

internal interface IAssetLoader<T>
    where T : Asset
{
    AssetHandle<T> Load(AssetRef<T> asset);
}
