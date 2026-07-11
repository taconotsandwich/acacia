using System.Text;
using System.Runtime.InteropServices;
using System.Numerics;
using Acacia.Engine;

namespace ScriptTestAssembly;

public static class TestHelper
{
    private static void EnsureGeneratedRuntime()
    {
        GeneratedRuntimeBootstrap.Initialize();
    }

    /// <summary>
    /// Replicates the thread mark <c>ScriptBridge.Guard</c> applies before any
    /// user code runs. The woven Tier-1 field accessors (e.g.
    /// <c>PlayerMover.Speed</c>) refuse to touch ECS field storage from an
    /// unmarked thread, so every entry point that can reach a woven field marks
    /// the calling native test thread exactly like the real dispatch path does.
    /// </summary>
    private static void MarkScriptThread()
    {
        ScriptThread.MarkCurrent();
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

    /// <summary>
    /// Create a detached PlayerMover. Its <c>Speed</c> field is woven into the
    /// ECS field blob, so no value is (or can be) assigned here: the test's
    /// native side seeds the entity's blob component — the same authority the
    /// TOML→blob loader has in production — before the first dispatch reads it.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "create_player_mover")]
    public static ulong CreatePlayerMover()
    {
        EnsureGeneratedRuntime();
        return MarshalHelper.Alloc(new PlayerMover());
    }

    [UnmanagedCallersOnly(EntryPoint = "create_start_counter")]
    public static ulong CreateStartCounter()
    {
        var counter = new StartCounter();
        return MarshalHelper.Alloc(counter);
    }

    [UnmanagedCallersOnly(EntryPoint = "create_awake_field_reader")]
    public static ulong CreateAwakeFieldReader()
    {
        EnsureGeneratedRuntime();
        return MarshalHelper.Alloc(new AwakeFieldReader());
    }

    [UnmanagedCallersOnly(EntryPoint = "reset_awake_field_reader")]
    public static void ResetAwakeFieldReader()
    {
        AwakeFieldReader.ResetObservations();
    }

    [UnmanagedCallersOnly(EntryPoint = "get_awake_observed_speed")]
    public static float GetAwakeObservedSpeed()
    {
        return AwakeFieldReader.ObservedSpeed;
    }

    [UnmanagedCallersOnly(EntryPoint = "awake_observed_default_label")]
    public static int AwakeObservedDefaultLabel()
    {
        return AwakeFieldReader.ObservedLabel == "awake-default" ? 1 : 0;
    }

    [UnmanagedCallersOnly(EntryPoint = "create_rmw_field_script")]
    public static ulong CreateRmwFieldScript()
    {
        EnsureGeneratedRuntime();
        return MarshalHelper.Alloc(new RmwFieldScript());
    }

    [UnmanagedCallersOnly(EntryPoint = "reset_rmw_field_script")]
    public static void ResetRmwFieldScript()
    {
        RmwFieldScript.ResetObservations();
    }

    [UnmanagedCallersOnly(EntryPoint = "rmw_field_script_observed")]
    public static int RmwFieldScriptObserved()
    {
        Vector3 position = RmwFieldScript.ObservedPosition;
        int flags = 0;
        if (position.X == 6f)
            flags |= 1 << 0;
        if (position.Y == 40f)
            flags |= 1 << 1;
        if (position.Z == 3f)
            flags |= 1 << 2;
        if (RmwFieldScript.ObservedCounter == 11)
            flags |= 1 << 3;
        if (RmwFieldScript.IndexEvaluations == 1)
            flags |= 1 << 4;
        if (RmwFieldScript.ThrowWasCaught)
            flags |= 1 << 5;
        return flags;
    }

    [UnmanagedCallersOnly(EntryPoint = "create_math_collection_script")]
    public static ulong CreateMathCollectionScript()
    {
        EnsureGeneratedRuntime();
        return MarshalHelper.Alloc(new MathCollectionScript());
    }

    [UnmanagedCallersOnly(EntryPoint = "reset_math_collection_script")]
    public static void ResetMathCollectionScript()
    {
        MathCollectionScript.ResetObservations();
    }

    [UnmanagedCallersOnly(EntryPoint = "math_collection_script_observed")]
    public static int MathCollectionScriptObserved()
    {
        return MathCollectionScript.ObservationFlags;
    }

    [UnmanagedCallersOnly(EntryPoint = "create_aggregate_lifecycle_script")]
    public static ulong CreateAggregateLifecycleScript()
    {
        EnsureGeneratedRuntime();
        return MarshalHelper.Alloc(new AggregateLifecycleScript());
    }

    [UnmanagedCallersOnly(EntryPoint = "reset_aggregate_lifecycle_script")]
    public static void ResetAggregateLifecycleScript()
    {
        AggregateLifecycleScript.ResetObservations();
    }

    [UnmanagedCallersOnly(EntryPoint = "aggregate_lifecycle_script_observed")]
    public static ulong AggregateLifecycleScriptObserved()
    {
        return AggregateLifecycleScript.ObservationFlags;
    }

    [UnmanagedCallersOnly(EntryPoint = "aggregate_lifecycle_try_subtype")]
    public static int AggregateLifecycleTrySubtype(ulong gcHandle)
    {
        MarkScriptThread();
        return MarshalHelper.GetBehaviour(gcHandle) is AggregateLifecycleScript script &&
            script.TryRejectSubtype() ? 1 : 0;
    }

    [UnmanagedCallersOnly(EntryPoint = "aggregate_lifecycle_mutate")]
    public static int AggregateLifecycleMutate(ulong gcHandle, int marker)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not AggregateLifecycleScript script)
            return 0;
        script.MutateForClone(marker);
        return 1;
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

            // The [SerializeField] AssetRef<NodeAsset> _prefab is woven into the
            // script's 16-byte ECS field-blob slot (tag 17) — the blob is the
            // authoritative store for the reference, so there is no managed
            // backing field and the reference no longer travels through the
            // ScriptSerializer. This detached-instance path pins that slot in
            // caller-owned memory, the same authority the TOML→blob loader has in
            // production, and round-trips the reference through the woven
            // setter/getter: SetPrefab writes the GUID, Prefab materializes the
            // live AssetRef<NodeAsset> back from it.
            MarkScriptThread();
            var spawner = new SerializedNodeSpawner();
            var storage = GC.AllocateArray<byte>(16, pinned: true);
            fixed (byte* blob = storage)
            {
                spawner.PinScriptFieldBlobForTests((IntPtr)blob, storage.Length);

                spawner.SetPrefab(AssetRef<NodeAsset>.From(assetId));
                if (spawner.Prefab.Id != assetId)
                    return -1;

                using var handle = Assets.Load(spawner.Prefab);
                var asset = handle.Ready.GetAwaiter().GetResult();
                if (asset.Id != assetId)
                    return -2;

                var node = asset.Spawn();
                return node.IsAlive ? 0 : -3;
            }
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine(ex);
            return -99;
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
    [UnmanagedCallersOnly(EntryPoint = "proxy_on_awake")]
    public static void ProxyOnAwake(ulong gcHandle, ulong entityBits)
    {
        MarkScriptThread();
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;
        Bind(behaviour, entityBits);
        if (behaviour is IAwake awake) awake.Awake();
    }

    [UnmanagedCallersOnly(EntryPoint = "proxy_on_start")]
    public static void ProxyOnStart(ulong gcHandle, ulong entityBits)
    {
        MarkScriptThread();
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;
        Bind(behaviour, entityBits);
        if (behaviour is IStart s) s.Start();
    }

    [UnmanagedCallersOnly(EntryPoint = "proxy_on_update")]
    public static void ProxyOnUpdate(ulong gcHandle, ulong entityBits, float deltaTime)
    {
        MarkScriptThread();
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;
        Bind(behaviour, entityBits);
        Acacia.Engine.Time.DeltaTime = deltaTime;
        if (behaviour is IUpdate u) u.Update();
    }

    [UnmanagedCallersOnly(EntryPoint = "proxy_on_fixed_update")]
    public static void ProxyOnFixedUpdate(ulong gcHandle, ulong entityBits, float fixedDeltaTime)
    {
        MarkScriptThread();
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;
        Bind(behaviour, entityBits);
        Acacia.Engine.Time.FixedDeltaTime = fixedDeltaTime;
        if (behaviour is IFixedUpdate f) f.FixedUpdate();
    }

    [UnmanagedCallersOnly(EntryPoint = "proxy_on_late_update")]
    public static void ProxyOnLateUpdate(ulong gcHandle, ulong entityBits, float deltaTime)
    {
        MarkScriptThread();
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;
        Bind(behaviour, entityBits);
        if (behaviour is ILateUpdate l) l.LateUpdate();
    }

    [UnmanagedCallersOnly(EntryPoint = "proxy_on_destroy")]
    public static void ProxyOnDestroy(ulong gcHandle, ulong entityBits)
    {
        MarkScriptThread();
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null) return;
        Bind(behaviour, entityBits);
        if (behaviour is IOnDestroy d) d.OnDestroy();
        MarshalHelper.Free(gcHandle);
    }

    /// <summary>
    /// Mirrors the native <c>ScriptBatchEntry</c> layout
    /// (<c>#[repr(C)] { gc_handle: u64, entity_bits: u64, flags: u32 }</c>).
    /// Defined locally because the engine's
    /// <c>ScriptBridge.ScriptBatchEntry</c> is internal to Acacia.Engine.
    /// </summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct BatchEntry
    {
        public ulong GcHandle;
        public ulong EntityBits;
        public uint Flags;
    }

    private const uint BatchFlagStart = 1u << 0;
    private const uint BatchFlagInvoke = 1u << 1;
    private const uint BatchPhaseUpdate = 0;
    private const uint BatchPhaseFixedUpdate = 1;
    private const uint BatchPhaseLateUpdate = 2;

    /// <summary>
    /// Same-ALC replica of <c>ScriptBridge.InvokeDispatchBatch</c> for the
    /// batched dispatch crossing: the Start pass (Update phase only) followed
    /// by the phase-callback pass, honoring the per-entry flags the native
    /// batch builder set.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "proxy_dispatch_batch")]
    public static unsafe void ProxyDispatchBatch(nint entriesPtr, int count, uint phase, float deltaTime)
    {
        MarkScriptThread();
        if (entriesPtr == 0 || count <= 0)
            return;
        var entries = (BatchEntry*)entriesPtr;

        if (phase == BatchPhaseUpdate)
        {
            for (int i = 0; i < count; i++)
            {
                var e = entries[i];
                if ((e.Flags & BatchFlagStart) == 0)
                    continue;
                var behaviour = MarshalHelper.GetBehaviour(e.GcHandle);
                if (behaviour == null)
                    continue;
                Bind(behaviour, e.EntityBits);
                if (behaviour is IStart s) s.Start();
            }
        }

        for (int i = 0; i < count; i++)
        {
            var e = entries[i];
            if ((e.Flags & BatchFlagInvoke) == 0)
                continue;
            var behaviour = MarshalHelper.GetBehaviour(e.GcHandle);
            if (behaviour == null)
                continue;
            Bind(behaviour, e.EntityBits);
            switch (phase)
            {
                case BatchPhaseUpdate:
                    Acacia.Engine.Time.DeltaTime = deltaTime;
                    if (behaviour is IUpdate u) u.Update();
                    break;
                case BatchPhaseFixedUpdate:
                    Acacia.Engine.Time.FixedDeltaTime = deltaTime;
                    if (behaviour is IFixedUpdate f) f.FixedUpdate();
                    break;
                case BatchPhaseLateUpdate:
                    if (behaviour is ILateUpdate l) l.LateUpdate();
                    break;
            }
        }
    }

    private static void Bind(AcaciaScript behaviour, ulong entityBits)
    {
        if (entityBits == 0)
            return;

        var entity = new Acacia.Engine.Entity { Bits = entityBits };
        behaviour.Entity = new Acacia.Engine.EntityRef(entity);
        behaviour.BindDimensionalTransform(entity);
    }

    // --- Hot-reload serialize/deserialize round-trip helpers ---

    /// <summary>
    /// Create a detached PlayerMover and register it with ScriptSerializer for
    /// hot-reload tracking. Returns the GCHandle value. <c>Speed</c> is woven
    /// (blob-owned): the value comes from the entity's blob component the test
    /// seeds natively, never from managed construction.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "create_tracked_player_mover")]
    public static ulong CreateTrackedPlayerMover()
    {
        EnsureGeneratedRuntime();
        var mover = new PlayerMover();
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
    /// Mutate a PlayerMover's woven Speed field via its GCHandle. Writes go
    /// through the woven property into the entity's ECS field blob, so the
    /// caller must have the mover attached and a world pointer installed on
    /// this thread (the Rust test wraps the call in an ambient-world scope).
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "set_player_mover_speed")]
    public static void SetPlayerMoverSpeed(ulong gcHandle, float newSpeed)
    {
        MarkScriptThread();
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour is PlayerMover mover)
            mover.Speed = newSpeed;
    }

    /// <summary>
    /// Get a PlayerMover's current woven Speed value via its GCHandle. Reads
    /// the entity's ECS field blob; same ambient-world requirement as
    /// <see cref="SetPlayerMoverSpeed"/>.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "get_player_mover_speed")]
    public static float GetPlayerMoverSpeed(ulong gcHandle)
    {
        MarkScriptThread();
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
