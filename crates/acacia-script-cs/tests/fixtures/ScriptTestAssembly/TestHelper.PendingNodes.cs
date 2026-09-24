using System.Runtime.InteropServices;
using Acacia.Engine;
using Acacia.Engine.Serialization;

namespace ScriptTestAssembly;

public static partial class TestHelper
{
    /// <summary>
    /// Spawns the node asset, which inside a deferred callback is a pending root,
    /// and reparents the live node <paramref name="liveBits"/> under it with
    /// <paramref name="mode"/>. Writes the spawned root to <paramref name="spawnedBits"/>.
    /// Returns 1 when the reparent throws <see cref="InvalidOperationException"/>,
    /// 0 when it succeeds, and a negative code when the setup fails.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "reparent_under_pending_spawn")]
    public static unsafe int ReparentUnderPendingSpawn(
        ulong gcHandle,
        byte* assetIdPtr,
        ulong liveBits,
        int mode,
        ulong* spawnedBits)
    {
        if (assetIdPtr == null || spawnedBits == null)
            return -100;

        try
        {
            EnsureGeneratedRuntime();
            var assetId = AssetId.From(UuidConvert.FromBigEndian(assetIdPtr));

            MarkScriptThread();
            if (MarshalHelper.GetBehaviour(gcHandle) is not SerializedNodeSpawner spawner)
                return -4;

            spawner.SetPrefab(AssetRef<NodeAsset>.From(assetId));
            using var handle = Assets.Load(spawner.Prefab);
            var root = handle.Ready.GetAwaiter().GetResult().Spawn();
            *spawnedBits = root.Inner.Bits;
            if (root is not Node3D)
                return -3;

            // The live node's own pose must read, so a throw below can only come
            // from the pending parent.
            var live = Node.FromEntity(new Entity { Bits = liveBits });
            _ = live.Require<Transform3D>().WorldPose;

            try
            {
                live.Reparent(root, (ReparentMode)mode);
            }
            catch (InvalidOperationException)
            {
                return 1;
            }

            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine(ex);
            return -99;
        }
    }
}
