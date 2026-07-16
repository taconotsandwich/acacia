using Acacia.Engine;

namespace ScriptTestAssembly;

public sealed partial class SerializedNodeSpawner : AcaciaScript
{
    [SerializeField] private AssetRef<NodeAsset> _prefab;

    public AssetRef<NodeAsset> Prefab => _prefab;

    public void SetPrefab(AssetRef<NodeAsset> prefab) => _prefab = prefab;
}
