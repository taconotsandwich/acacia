using System.Text;
using System.Runtime.InteropServices;
using Acacia.Engine;

namespace ScriptTestAssembly;

public static class TestHelper
{
    private static void EnsureGeneratedRuntime()
    {
        GeneratedRuntimeBootstrap.Initialize();
    }

    [UnmanagedCallersOnly(EntryPoint = "initialize_test_serialization")]
    public static int InitializeTestSerialization()
    {
        try
        {
            EnsureGeneratedRuntime();
            return 0;
        }
        catch
        {
            return -1;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "create_player_mover")]
    public static ulong CreatePlayerMover(float speed)
    {
        var mover = new PlayerMover { Speed = speed };
        return MarshalHelper.Alloc(mover);
    }

    [UnmanagedCallersOnly(EntryPoint = "create_start_counter")]
    public static ulong CreateStartCounter()
    {
        var counter = new StartCounter();
        return MarshalHelper.Alloc(counter);
    }

    [UnmanagedCallersOnly(EntryPoint = "create_lookup_target")]
    public static ulong CreateLookupTarget()
    {
        return MarshalHelper.Alloc(new LookupTarget());
    }

    [UnmanagedCallersOnly(EntryPoint = "create_lookup_probe")]
    public static ulong CreateLookupProbe()
    {
        return MarshalHelper.Alloc(new LookupProbe());
    }

    [UnmanagedCallersOnly(EntryPoint = "reset_lookup_probe")]
    public static void ResetLookupProbe()
    {
        LookupProbe.Flags = 0;
    }

    [UnmanagedCallersOnly(EntryPoint = "get_lookup_probe_flags")]
    public static int GetLookupProbeFlags()
    {
        return LookupProbe.Flags;
    }

    [UnmanagedCallersOnly(EntryPoint = "get_start_count")]
    public static int GetStartCount()
    {
        return StartCounter.StartCount;
    }

    [UnmanagedCallersOnly(EntryPoint = "proxy_data_load")]
    public static unsafe int ProxyDataLoad(
        byte* assetIdPtr,
        int assetIdLen,
        ulong typeId,
        byte* tomlPtr,
        int tomlLen)
    {
        var assetId = Encoding.UTF8.GetString(assetIdPtr, assetIdLen);
        var toml = Encoding.UTF8.GetString(tomlPtr, tomlLen);
        return DataBridge.CacheDataAsset(assetId, toml);
    }

    [UnmanagedCallersOnly(EntryPoint = "load_test_stats_asset")]
    public static unsafe int LoadTestStatsAsset(byte* assetIdPtr)
    {
        if (assetIdPtr == null)
            return -100;

        try
        {
            var assetId = AssetId.From(UuidConvert.FromBigEndian(assetIdPtr));
            using var handle = Assets.Load(AssetRef<TestStats>.From(assetId));
            var asset = handle.Ready.GetAwaiter().GetResult();

            if (asset.Id != assetId)
                return -1;
            if (Math.Abs(asset.Damage - 25.5f) > 0.001f)
                return -2;
            if (asset.Level != 7)
                return -3;
            if (asset.Name != "Sword")
                return -4;

            return 0;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine(ex);
            return -99;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "load_serialized_node_asset_and_spawn")]
    public static unsafe int LoadSerializedNodeAssetAndSpawn(byte* assetIdPtr)
    {
        if (assetIdPtr == null)
            return -100;

        try
        {
            EnsureGeneratedRuntime();
            var assetId = AssetId.From(UuidConvert.FromBigEndian(assetIdPtr));
            ScriptSerializer.CompleteReload();

            var source = new SerializedNodeSpawner();
            source.SetPrefab(AssetRef<NodeAsset>.From(assetId));
            var snapshot = ScriptSerializer.SerializeAll();

            ScriptSerializer.CompleteReload();
            var target = new SerializedNodeSpawner();
            ScriptSerializer.DeserializeAll(snapshot);

            if (target.Prefab.Id != assetId)
                return -1;

            using var handle = Assets.Load(target.Prefab);
            var asset = handle.Ready.GetAwaiter().GetResult();
            if (asset.Id != assetId)
                return -2;

            var node = asset.Spawn();
            return node.IsAlive ? 0 : -3;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine(ex);
            return -99;
        }
        finally
        {
            ScriptSerializer.CompleteReload();
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "reset_start_count")]
    public static void ResetStartCount()
    {
        StartCounter.StartCount = 0;
    }

    /// <summary>
    /// Directly call Start() on the object referenced by gcHandle.
    /// Returns 1 if the object is a StartCounter and Start() was called, 0 otherwise.
    /// Used to verify GCHandle round-trip works independently of ScriptBridge.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "invoke_start_via_handle")]
    public static int InvokeStartViaHandle(ulong gcHandle)
    {
        var obj = MarshalHelper.GetBehaviour(gcHandle);
        if (obj is StartCounter sc)
        {
            sc.Start();
            return 1;
        }
        return 0;
    }

    /// <summary>
    /// Proxy callbacks for lifecycle dispatch. These replicate the ScriptBridge
    /// logic using types from the SAME assembly-load context as ScriptTestAssembly,
    /// avoiding the cross-context type identity issues that arise when
    /// Acacia.Engine.dll is loaded into two separate isolated contexts.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "proxy_on_start")]
    public static void ProxyOnStart(ulong gcHandle, ulong entityBits)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;
        Bind(behaviour, entityBits);
        if (behaviour is IStart s) s.Start();
    }

    [UnmanagedCallersOnly(EntryPoint = "proxy_on_update")]
    public static void ProxyOnUpdate(ulong gcHandle, ulong entityBits, float deltaTime)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;
        Bind(behaviour, entityBits);
        Acacia.Engine.Time.DeltaTime = deltaTime;
        if (behaviour is IUpdate u) u.Update();
    }

    [UnmanagedCallersOnly(EntryPoint = "proxy_on_fixed_update")]
    public static void ProxyOnFixedUpdate(ulong gcHandle, ulong entityBits, float fixedDeltaTime)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;
        Bind(behaviour, entityBits);
        Acacia.Engine.Time.FixedDeltaTime = fixedDeltaTime;
        if (behaviour is IFixedUpdate f) f.FixedUpdate();
    }

    [UnmanagedCallersOnly(EntryPoint = "proxy_on_late_update")]
    public static void ProxyOnLateUpdate(ulong gcHandle, ulong entityBits, float deltaTime)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;
        Bind(behaviour, entityBits);
        if (behaviour is ILateUpdate l) l.LateUpdate();
    }

    [UnmanagedCallersOnly(EntryPoint = "proxy_on_destroy")]
    public static void ProxyOnDestroy(ulong gcHandle, ulong entityBits)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;
        Bind(behaviour, entityBits);
        if (behaviour is IOnDestroy d) d.OnDestroy();
        Acacia.Engine.ManagedComponentStore.Untrack(behaviour);
        MarshalHelper.Free(gcHandle);
    }

    private static void Bind(AcaciaScript behaviour, ulong entityBits)
    {
        if (entityBits == 0)
            return;

        var entity = new Acacia.Engine.Entity { Bits = entityBits };
        behaviour.Entity = new Acacia.Engine.EntityRef(entity);
        behaviour.BindDimensionalTransform(entity);
        Acacia.Engine.ManagedComponentStore.Track(behaviour);
    }

    // --- Hot-reload serialize/deserialize round-trip helpers ---

    /// <summary>
    /// Create a PlayerMover with the given speed and register it with ScriptSerializer
    /// for hot-reload tracking. Returns the GCHandle value.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "create_tracked_player_mover")]
    public static ulong CreateTrackedPlayerMover(float speed)
    {
        var mover = new PlayerMover { Speed = speed };
        ScriptSerializer.Track(mover);
        return MarshalHelper.Alloc(mover);
    }

    /// <summary>
    /// Serialize all tracked instances and return the serialized data length.
    /// The data is stored internally for a subsequent DeserializeTracked call.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "serialize_tracked")]
    public static int SerializeTracked()
    {
        EnsureGeneratedRuntime();
        _lastSerializedData = ScriptSerializer.SerializeAll();
        return _lastSerializedData.Length;
    }

    private static byte[]? _lastSerializedData;

    /// <summary>
    /// Mutate a PlayerMover's Speed field via its GCHandle. Used to change
    /// state before deserializing to verify that deserialization restores
    /// the original value.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "set_player_mover_speed")]
    public static void SetPlayerMoverSpeed(ulong gcHandle, float newSpeed)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour is PlayerMover mover)
            mover.Speed = newSpeed;
    }

    /// <summary>
    /// Get a PlayerMover's current Speed field via its GCHandle.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "get_player_mover_speed")]
    public static float GetPlayerMoverSpeed(ulong gcHandle)
    {
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour is PlayerMover mover)
            return mover.Speed;
        return -1.0f;
    }

    /// <summary>
    /// Deserialize the data from the last SerializeTracked call, restoring
    /// field values into tracked instances.
    /// Returns 0 on success, -1 on error.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "deserialize_tracked")]
    public static int DeserializeTracked()
    {
        try
        {
            EnsureGeneratedRuntime();
            if (_lastSerializedData == null || _lastSerializedData.Length == 0)
                return -1;
            ScriptSerializer.DeserializeAll(_lastSerializedData);
            _lastSerializedData = null;
            return 0;
        }
        catch
        {
            return -1;
        }
    }

    /// <summary>
    /// Create a StartCounter and register it with ScriptSerializer.
    /// Returns the GCHandle value.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "create_tracked_start_counter")]
    public static ulong CreateTrackedStartCounter()
    {
        var counter = new StartCounter();
        ScriptSerializer.Track(counter);
        return MarshalHelper.Alloc(counter);
    }
}
