using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;

namespace ScriptTestAssembly;

public static partial class TestHelper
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

    [UnmanagedCallersOnly(EntryPoint = "is_loaded_from_its_file")]
    public static int IsLoadedFromItsFile() => File.Exists(typeof(TestHelper).Assembly.Location) ? 1 : 0;

    [UnmanagedCallersOnly(EntryPoint = "verify_entry_package_serializer_composition")]
    public static int VerifyEntryPackageSerializerComposition()
    {
        try
        {
            EnsureGeneratedRuntime();
            ScriptSerializer.CompleteReload();
            const ulong entryEntityBits = 0x0000_0001_0000_2001;
            const ulong packageEntityBits = 0x0000_0001_0000_2002;
            var entry = new PlayerMover { Entity = new Entity(entryEntityBits) };
            var package = new ScriptPackageAssembly.ReferencedPackageScript
            {
                Entity = new Entity(packageEntityBits),
            };
            byte[] snapshot = ScriptSerializer.SerializeAll();

            Dictionary<string, object> document = BinaryValueReader.DecodeTable(snapshot);
            if (
                document.Count != 2
                || !HoldsOnlyEntity(document, "ScriptTestAssembly.PlayerMover", entryEntityBits)
                || !HoldsOnlyEntity(document, "ScriptPackageAssembly.ReferencedPackageScript", packageEntityBits)
            )
            {
                return -1;
            }

            ScriptSerializer.DeserializeAll(snapshot);
            GC.KeepAlive(entry);
            GC.KeepAlive(package);
            return 0;
        }
        catch
        {
            return -1;
        }
        finally
        {
            ScriptSerializer.CompleteReload();
        }
    }

    private static bool HoldsOnlyEntity(Dictionary<string, object> document, string typeName, ulong entityBits) =>
        document.TryGetValue(typeName, out object? entities)
        && entities is Dictionary<string, object> byEntity
        && byEntity.Count == 1
        && byEntity.ContainsKey(entityBits.ToString(System.Globalization.CultureInfo.InvariantCulture));

    [UnmanagedCallersOnly(EntryPoint = "create_player_mover")]
    public static ulong CreatePlayerMover()
    {
        EnsureGeneratedRuntime();
        return MarshalHelper.Alloc(new PlayerMover());
    }

    [UnmanagedCallersOnly(EntryPoint = "create_empty_update_script")]
    public static ulong CreateEmptyUpdateScript()
    {
        EnsureGeneratedRuntime();
        return MarshalHelper.Alloc(new EmptyUpdateScript());
    }

    [UnmanagedCallersOnly(EntryPoint = "create_enabled_lifecycle_script")]
    public static ulong CreateEnabledLifecycleScript()
    {
        EnsureGeneratedRuntime();
        return MarshalHelper.Alloc(new EnabledLifecycleScript());
    }

    [UnmanagedCallersOnly(EntryPoint = "reset_enabled_lifecycle_script")]
    public static void ResetEnabledLifecycleScript()
    {
        EnabledLifecycleScript.Reset();
    }

    [UnmanagedCallersOnly(EntryPoint = "enabled_lifecycle_script_counts")]
    public static ulong EnabledLifecycleScriptCounts()
    {
        return (uint)EnabledLifecycleScript.UpdateCount | ((ulong)(uint)EnabledLifecycleScript.DisableCount << 32);
    }

    [UnmanagedCallersOnly(EntryPoint = "set_enabled_lifecycle_script_enabled")]
    public static int SetEnabledLifecycleScriptEnabled(ulong gcHandle, int enabled)
    {
        MarkScriptThread();
        if (MarshalHelper.GetBehaviour(gcHandle) is not EnabledLifecycleScript script)
            return -1;
        try
        {
            script.Enabled = enabled != 0;
            return 0;
        }
        catch
        {
            return -2;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "enabled_lifecycle_script_disabled_cancelled")]
    public static int EnabledLifecycleScriptDisabledCancelled(ulong gcHandle)
    {
        return
            MarshalHelper.GetBehaviour(gcHandle) is EnabledLifecycleScript script
            && script.Disabled.IsCancellationRequested
            ? 1
            : 0;
    }

    [UnmanagedCallersOnly(EntryPoint = "reset_empty_update_count")]
    public static void ResetEmptyUpdateCount()
    {
        EmptyUpdateScript.Reset();
    }

    [UnmanagedCallersOnly(EntryPoint = "get_empty_update_count")]
    public static int GetEmptyUpdateCount()
    {
        return EmptyUpdateScript.UpdateCount;
    }

    [UnmanagedCallersOnly(EntryPoint = "free_test_handle")]
    public static void FreeTestHandle(ulong handle)
    {
        MarshalHelper.Free(handle);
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

    [UnmanagedCallersOnly(EntryPoint = "create_renamed_fields_script")]
    public static ulong CreateRenamedFieldsScript()
    {
        EnsureGeneratedRuntime();
        return MarshalHelper.Alloc(new RenamedFieldsScript());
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
        return MarshalHelper.GetBehaviour(gcHandle) is AggregateLifecycleScript script && script.TryRejectSubtype()
            ? 1
            : 0;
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
        byte* payloadPtr,
        int payloadLen
    )
    {
        var assetId = Encoding.UTF8.GetString(assetIdPtr, assetIdLen);
        return DataBridge.CacheDataAsset(assetId, new ReadOnlySpan<byte>(payloadPtr, payloadLen));
    }

    [UnmanagedCallersOnly(EntryPoint = "load_test_stats_asset")]
    public static unsafe int LoadTestStatsAsset(byte* assetIdPtr)
    {
        if (assetIdPtr == null)
            return -100;

        try
        {
            var assetId = AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(assetIdPtr, 16)));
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

    [UnmanagedCallersOnly(EntryPoint = "create_serialized_node_spawner")]
    public static ulong CreateSerializedNodeSpawner() => MarshalHelper.Alloc(new SerializedNodeSpawner());

    [UnmanagedCallersOnly(EntryPoint = "load_serialized_node_asset_and_spawn")]
    public static unsafe int LoadSerializedNodeAssetAndSpawn(ulong gcHandle, byte* assetIdPtr)
    {
        if (assetIdPtr == null)
            return -100;

        try
        {
            EnsureGeneratedRuntime();
            var assetId = AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(assetIdPtr, 16)));

            MarkScriptThread();
            if (MarshalHelper.GetBehaviour(gcHandle) is not SerializedNodeSpawner spawner)
                return -4;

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
    [UnmanagedCallersOnly(EntryPoint = "proxy_on_start")]
    public static void ProxyOnStart(ulong gcHandle, ulong entityBits)
    {
        MarkScriptThread();
        var behaviour = MarshalHelper.GetBehaviour(gcHandle);
        if (behaviour == null)
            return;
        Bind(behaviour, entityBits);
        if (behaviour is IStart s)
            s.Start();
    }

    [UnmanagedCallersOnly(EntryPoint = "proxy_dispatch_packet")]
    public static uint ProxyDispatchPacket(nint packetPtr, uint packetLen) =>
        ScriptBridge.InvokeDispatchPacket(packetPtr, packetLen);

    private static void Bind(AcaciaScript behaviour, ulong entityBits)
    {
        if (entityBits == 0)
            return;

        var entity = new Acacia.Engine.Entity(entityBits);
        behaviour.Entity = entity;
        behaviour.BindDimensionalTransform(entity);
    }

    // --- Hot-reload serialize/deserialize round-trip helpers ---

    /// <summary>
    /// Create a detached PlayerMover and register it with ScriptSerializer for
    /// hot-reload tracking. Returns the GCHandle value. <c>Speed</c> is woven
    /// (blob-owned): the value comes from the entity's blob component the test
    /// seeds natively, never from managed construction. The round trip starts
    /// here, so it first clears the scripts earlier tests left tracked in this
    /// shared runtime (every script tracks itself when constructed):
    /// SerializeAll rejects one that was never bound to an entity.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = "create_tracked_player_mover")]
    public static ulong CreateTrackedPlayerMover()
    {
        EnsureGeneratedRuntime();
        ScriptSerializer.CompleteReload();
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

    [UnmanagedCallersOnly(EntryPoint = "verify_clock_table_phase1")]
    public static int VerifyClockTablePhase1()
    {
        try
        {
            EnsureGeneratedRuntime();
            if (!Application.IsPlaying)
                return -1;
            Time.AddClock(new ClockId("cutscene"));
            if (!Time.HasClock(new ClockId("cutscene")))
                return -2;
            Time.SetClockScale(new ClockId("cutscene"), 2.0f);
            Time.TimeScale = 0.0f;
            if (!Application.IsPlaying)
                return -3;
            if (Time.TimeScale != 0.0f)
                return -4;
            return 0;
        }
        catch
        {
            return -99;
        }
    }

    [UnmanagedCallersOnly(EntryPoint = "verify_clock_table_phase2")]
    public static int VerifyClockTablePhase2()
    {
        try
        {
            if (!Application.IsPlaying)
                return -10;
            if (Time.ElapsedTime != 0.0 || Time.Game.DeltaTime != 0.0f)
                return -11;
            if (MathF.Abs(Time.UnscaledDeltaTime - 0.25f) > 1e-4f)
                return -12;
            if (Math.Abs(Time.UnscaledElapsedTime - 0.25) > 1e-4)
                return -13;
            if (
                !Time.TryGetClock(new ClockId("cutscene"), out ClockState cutscene)
                || MathF.Abs(cutscene.Scale - 2.0f) > 1e-4f
                || cutscene.Paused
                || MathF.Abs(cutscene.DeltaTime - 0.5f) > 1e-4f
                || Math.Abs(cutscene.ElapsedTime - 0.5) > 1e-4
            )
            {
                return -14;
            }
            Time.RemoveClock(new ClockId("cutscene"));
            if (Time.TryGetClock(new ClockId("cutscene"), out _))
                return -16;
            Time.TimeScale = 1.0f;
            return Time.HasClock(new ClockId("cutscene")) ? -15 : 0;
        }
        catch
        {
            return -99;
        }
    }
}
