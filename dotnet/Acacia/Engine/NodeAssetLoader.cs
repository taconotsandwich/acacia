using System.Diagnostics.CodeAnalysis;

namespace Acacia.Engine;

internal sealed class NodeAssetLoader : IAssetLoader<NodeAsset>
{
    public AssetHandle<NodeAsset> Load(AssetRef<NodeAsset> asset)
    {
        NodeAsset nodeAsset;
        try
        {
            nodeAsset = NodeAsset.Load(asset, ownsHandle: false);
        }
        catch (InvalidOperationException ex)
        {
            return new AssetHandle<NodeAsset>(
                asset,
                handle: 0,
                ownsHandle: false,
                state: () => AssetState.Failed,
                progress: () => 0f,
                error: () => ex.Message
            );
        }

        return Wrap(asset, nodeAsset);
    }

    public bool TryGetLoaded(AssetRef<NodeAsset> asset, [NotNullWhen(true)] out AssetHandle<NodeAsset>? handle)
    {
        if (!NodeAsset.TryGetLoaded(asset, ownsHandle: false, out NodeAsset? nodeAsset))
        {
            handle = null;
            return false;
        }

        handle = Wrap(asset, nodeAsset);
        return true;
    }

    private static AssetHandle<NodeAsset> Wrap(AssetRef<NodeAsset> asset, NodeAsset nodeAsset) =>
        new(
            asset,
            nodeAsset.Handle,
            nodeAsset,
            ownsHandle: true,
            release: NativeMethods.acacia_node_asset_unload,
            state: () => nodeAsset.State,
            progress: () => nodeAsset.Progress
        );
}
