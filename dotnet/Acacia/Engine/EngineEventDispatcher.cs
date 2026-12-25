using System.Buffers;
using Acacia.Engine.Physics;
#if !ACACIA_BROWSER && (!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING)
using System.Runtime.InteropServices;
#endif

namespace Acacia.Engine;

internal static class EngineEventDispatcher
{
    internal const uint DrainFlagAdvanceCursor = 1u << 0;

    internal const uint BatchStatusInvalidCursor = 1u << 0;
    internal const uint BatchStatusCursorOverrun = 1u << 1;
    internal const uint BatchStatusInsufficientBuffer = 1u << 2;

    private const int DefaultEventCapacity = 256;
    private const int DefaultArenaCapacity = 4096;

    // A handler can drain again while its own drain holds a buffer of the same size.
    private const int MaxNestedDrains = 8;

    // The shared pool hands its arrays back to the runtime when a garbage collection finds memory
    // under pressure, so the next frame's drain would allocate both buffers. These pools keep what
    // they have handed out for as long as the process runs. The arena one names its limit because
    // a frame's payloads can pass the 1 MiB a pool keeps by default.
    private static readonly ArrayPool<FfiEngineEvent> EventPool = ArrayPool<FfiEngineEvent>.Create();
    private static readonly ArrayPool<byte> ArenaPool = ArrayPool<byte>.Create(Array.MaxLength, MaxNestedDrains);

    private struct DispatchContext
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TWEENING
        internal Tweening.TweenDispatchState? TweenFailures;
#endif

        internal readonly void ThrowFailures()
        {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TWEENING
            TweenFailures?.ThrowFailures();
#endif
        }
    }

    internal static void DrainAndDispatchAll()
    {
        DispatchContext context = default;
        DrainAndDispatchCore(
            EngineEventBlock.AllMask,
            allowMissingQueue: true,
            standaloneNet: false,
            shouldStop: null,
            stopState: 0,
            ref context
        );
        Events.Swap();
        context.ThrowFailures();
    }

    internal static void DrainAndDispatch(uint domainMask) =>
        DrainAndDispatch(domainMask, shouldStop: null, stopState: 0);

    internal static void DrainAndDispatch(uint domainMask, Func<ulong, bool>? shouldStop, ulong stopState)
    {
        DispatchContext context = default;
        DrainAndDispatchCore(
            domainMask,
            allowMissingQueue: true,
            standaloneNet: false,
            shouldStop,
            stopState,
            ref context
        );
        context.ThrowFailures();
    }

#if !ACACIA_BROWSER && (!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING)
    private static IntPtr _standaloneEventsDrainExport;

    internal static void DrainAndDispatchStandalone(uint domainMask)
    {
        DispatchContext context = default;
        DrainAndDispatchCore(
            domainMask,
            allowMissingQueue: true,
            standaloneNet: true,
            shouldStop: null,
            stopState: 0,
            ref context
        );
        context.ThrowFailures();
    }

    private static unsafe StatusCode DrainStandaloneNetEvents(
        uint domainMask,
        ulong entityFilter,
        ulong cursor,
        uint flags,
        IntPtr outEvents,
        int eventCapacity,
        IntPtr outArena,
        int arenaCapacity,
        IntPtr outInfo
    )
    {
        IntPtr export = Volatile.Read(ref _standaloneEventsDrainExport);
        if (export == IntPtr.Zero)
        {
            IntPtr handle = NativeLibraryResolver.GetAuthenticatedNetLibraryHandle();
            if (!NativeLibrary.TryGetExport(handle, "acacia_events_drain", out export))
                throw new EntryPointNotFoundException("Loaded acacia_net library is missing 'acacia_events_drain'.");
            Volatile.Write(ref _standaloneEventsDrainExport, export);
        }
        var fn = (delegate* unmanaged[Cdecl]<uint, ulong, ulong, uint, IntPtr, int, IntPtr, int, IntPtr, int>)export;
        return (StatusCode)fn(
            domainMask,
            entityFilter,
            cursor,
            flags,
            outEvents,
            eventCapacity,
            outArena,
            arenaCapacity,
            outInfo
        );
    }
#endif

    private static unsafe void DrainAndDispatchCore(
        uint domainMask,
        bool allowMissingQueue,
        bool standaloneNet,
        Func<ulong, bool>? shouldStop,
        ulong stopState,
        ref DispatchContext context
    )
    {
        FfiEngineEvent[] events = EventPool.Rent(DefaultEventCapacity);
        byte[] arena = ArenaPool.Rent(DefaultArenaCapacity);
        try
        {
            while (true)
            {
                FfiEngineEventBatchInfo info = default;
                fixed (FfiEngineEvent* eventPtr = events)
                fixed (byte* arenaPtr = arena)
                {
                    StatusCode status;
#if !ACACIA_BROWSER && (!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING)
                    if (standaloneNet)
                    {
                        status = DrainStandaloneNetEvents(
                            domainMask,
                            0,
                            0,
                            DrainFlagAdvanceCursor,
                            (IntPtr)eventPtr,
                            events.Length,
                            (IntPtr)arenaPtr,
                            arena.Length,
                            (IntPtr)(&info)
                        );
                    }
                    else
#endif
                    {
                        status = NativeMethods.acacia_events_drain(
                            domainMask,
                            0,
                            0,
                            DrainFlagAdvanceCursor,
                            (IntPtr)eventPtr,
                            events.Length,
                            (IntPtr)arenaPtr,
                            arena.Length,
                            (IntPtr)(&info)
                        );
                    }
                    if (status != StatusCode.Ok)
                    {
                        if (allowMissingQueue && status == StatusCode.InternalError)
                        {
#if !ACACIA_BROWSER && (!ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING)
                            if (standaloneNet)
                                NativeMethods.acacia_net_clear_error();
                            else
#endif
                                _ = NativeErrors.TakeLastError();
                            return;
                        }
                        string detail = standaloneNet
                            ? $"Failed to drain standalone network events (status {status})"
                            : NativeErrors.Describe("Failed to drain engine events", status);
                        throw new InvalidOperationException(detail);
                    }
                }

                if ((info.StatusFlags & BatchStatusInsufficientBuffer) != 0 && info.ReadCount == 0)
                {
                    int neededEvents = Math.Max(events.Length * 2, (int)Math.Min(info.TotalAvailable, int.MaxValue));
                    int neededArena = Math.Max(arena.Length * 2, (int)Math.Min(info.ArenaWritten, int.MaxValue));
                    EventPool.Return(events);
                    ArenaPool.Return(arena);
                    events = EventPool.Rent(neededEvents);
                    arena = ArenaPool.Rent(neededArena);
                    continue;
                }

                if (info.ReadCount > 0)
                {
                    int count = checked((int)info.ReadCount);
                    int arenaBytes = checked((int)info.ArenaWritten);
                    if (DispatchBatch(events, count, arena, arenaBytes, shouldStop, stopState, ref context))
                        return;
                }

                if (shouldStop is not null && shouldStop(stopState))
                    return;

                if (info.ReadCount >= info.TotalAvailable)
                    break;
            }
        }
        finally
        {
            EventPool.Return(events);
            ArenaPool.Return(arena);
        }
    }

    internal static void DispatchBatch(ReadOnlySpan<FfiEngineEvent> records, ReadOnlySpan<byte> arena)
    {
        byte[] arenaCopy = arena.IsEmpty ? Array.Empty<byte>() : arena.ToArray();
        DispatchContext context = default;
        DispatchBatchCore(records, arenaCopy, shouldStop: null, stopState: 0, ref context);
        context.ThrowFailures();
    }

    private static bool DispatchBatch(
        FfiEngineEvent[] records,
        int count,
        byte[] arena,
        int arenaBytes,
        Func<ulong, bool>? shouldStop,
        ulong stopState,
        ref DispatchContext context
    )
    {
        return DispatchBatchCore(records.AsSpan(0, count), arena, shouldStop, stopState, ref context);
    }

    private static bool DispatchBatchCore(
        ReadOnlySpan<FfiEngineEvent> records,
        byte[] arena,
        Func<ulong, bool>? shouldStop,
        ulong stopState,
        ref DispatchContext context
    )
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        InputSession inputSession = InputSession.Current;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO
        ulong audioGeneration = AudioEventDispatcher.CurrentGeneration;
#else
        ulong audioGeneration = 0;
#endif
        for (int i = 0; i < records.Length; i++)
        {
            ref readonly FfiEngineEvent evt = ref records[i];
            int offset = checked((int)evt.PayloadOffset);
            int length = checked((int)evt.PayloadLen);
            ReadOnlySpan<byte> payload = length == 0 ? ReadOnlySpan<byte>.Empty : arena.AsSpan(offset, length);
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
            if ((evt.EventId & 0xFF00) == EngineEventBlock.Input)
            {
                if (!inputSession.HasEnded)
                {
                    DispatchInput(in evt, arena, offset, length, payload);
                }
                if (shouldStop is not null && shouldStop(stopState))
                    return true;
                continue;
            }
#endif
            DispatchRecord(in evt, payload, audioGeneration, ref context);
            if (shouldStop is not null && shouldStop(stopState))
                return true;
        }
        return false;
    }

    internal static void DispatchRecord(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        DispatchContext context = default;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO
        ulong audioGeneration = AudioEventDispatcher.CurrentGeneration;
#else
        ulong audioGeneration = 0;
#endif
        DispatchRecord(in evt, payload, audioGeneration, ref context);
        context.ThrowFailures();
    }

    private static void DispatchRecord(
        in FfiEngineEvent evt,
        ReadOnlySpan<byte> payload,
        ulong audioGeneration,
        ref DispatchContext context
    )
    {
        switch (evt.EventId & 0xFF00)
        {
            case EngineEventBlock.Core:
                DispatchCore(in evt);
                break;
            case EngineEventBlock.Input:
            {
                byte[] arena = payload.IsEmpty ? Array.Empty<byte>() : payload.ToArray();
                DispatchInput(in evt, arena, 0, arena.Length, arena);
                break;
            }
            case EngineEventBlock.Physics2D:
                DispatchPhysics2D(in evt, payload);
                break;
            case EngineEventBlock.Physics3D:
                DispatchPhysics3D(in evt, payload);
                break;
            case EngineEventBlock.Tween:
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TWEENING
                Tweening.TweenDispatch.DeliverEngineEvent(in evt, ref context.TweenFailures);
#endif
                break;
            case EngineEventBlock.UI:
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI
                DispatchUI(in evt, payload);
#endif
                break;
            case EngineEventBlock.Animation:
                DispatchAnimation(in evt, payload);
                break;
            case EngineEventBlock.Audio:
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO
                AudioEventDispatcher.DispatchEngineEvent(in evt, payload, audioGeneration);
#endif
                break;
            case EngineEventBlock.Particles:
#if !ACACIA_ENGINE_PACKAGE_FILTERED
                Particles.ParticleEventDispatcher.DispatchEngineEvent(in evt);
#elif ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D
                Particles.ParticleEventDispatcher.DispatchEngineEvent(in evt);
#endif
                break;
            case EngineEventBlock.VideoNet:
                if (evt.EventId <= EngineEventId.VideoError)
                {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_VIDEO
                    Video.VideoEvents.DispatchEngineEvent(in evt, payload);
#endif
                }
                else
                {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
                    Networking.NetPump.DispatchEngineEvent(in evt, payload);
#endif
                }
                break;
        }
    }

    private static void DispatchInput(
        in FfiEngineEvent evt,
        byte[] arena,
        int payloadOffset,
        int payloadLength,
        ReadOnlySpan<byte> payload
    )
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        switch (evt.EventId)
        {
            case EngineEventId.InputAction:
            case EngineEventId.InputActionActuated:
                InputCallbackDispatcher.DispatchEvent(in evt, arena, payloadOffset, payloadLength);
                break;
            case EngineEventId.InputDeviceConnected:
            case EngineEventId.InputDeviceDisconnected:
            case EngineEventId.InputUnpairedDeviceUse:
                InputDeviceEventDispatcher.DispatchEvent(in evt, payload);
                break;
            case EngineEventId.InputSchemeChanged:
                SchemeChangedDispatcher.DispatchEvent(in evt, payload);
                break;
        }
#endif
    }

    private static void DispatchPhysics2D(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
        switch (evt.EventId)
        {
            case EngineEventId.Physics2DCollision:
            {
                var (forSource, forTarget) = Collisions2D(in evt, payload);
                if (forSource is { } source)
                {
                    Events.SendTo(source.Receiver, source);
                }
                if (forTarget is { } target)
                {
                    Events.SendTo(target.Receiver, target);
                }
                break;
            }
            case EngineEventId.Physics2DTrigger:
            {
                var phase = (PhysicsEventPhase)checked((byte)evt.U320);
                Node? nodeA = TryLiveNode(evt.SourceEntity);
                Node? nodeB = TryLiveNode(evt.TargetEntity);
                if (nodeA is not null)
                {
                    Events.SendTo(nodeA, new global::Acacia.Engine.Physics2D.TriggerEvent2D(nodeA, nodeB, phase));
                }
                if (nodeB is not null)
                {
                    Events.SendTo(nodeB, new global::Acacia.Engine.Physics2D.TriggerEvent2D(nodeB, nodeA, phase));
                }
                break;
            }
            case EngineEventId.Physics2DJointBroken:
            {
                Events.Send(
                    new global::Acacia.Engine.Physics2D.JointBrokenEvent2D(
                        TryLiveNode(evt.SourceEntity),
                        TryLiveNode(evt.TargetEntity),
                        TryLiveNode(evt.U64Aux),
                        evt.F320,
                        evt.F321
                    )
                );
                break;
            }
        }
#endif
    }

    private static void DispatchPhysics3D(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
        switch (evt.EventId)
        {
            case EngineEventId.Physics3DCollision:
            {
                var (forSource, forTarget) = Collisions3D(in evt, payload);
                if (forSource is { } source)
                {
                    Events.SendTo(source.Receiver, source);
                }
                if (forTarget is { } target)
                {
                    Events.SendTo(target.Receiver, target);
                }
                break;
            }
            case EngineEventId.Physics3DTrigger:
            {
                var phase = (PhysicsEventPhase)checked((byte)evt.U320);
                Node? nodeA = TryLiveNode(evt.SourceEntity);
                Node? nodeB = TryLiveNode(evt.TargetEntity);
                if (nodeA is not null)
                {
                    Events.SendTo(nodeA, new global::Acacia.Engine.Physics3D.TriggerEvent3D(nodeA, nodeB, phase));
                }
                if (nodeB is not null)
                {
                    Events.SendTo(nodeB, new global::Acacia.Engine.Physics3D.TriggerEvent3D(nodeB, nodeA, phase));
                }
                break;
            }
            case EngineEventId.Physics3DJointBroken:
            {
                Events.Send(
                    new global::Acacia.Engine.Physics3D.JointBrokenEvent3D(
                        TryLiveNode(evt.SourceEntity),
                        TryLiveNode(evt.TargetEntity),
                        TryLiveNode(evt.U64Aux),
                        evt.F320,
                        evt.F321
                    )
                );
                break;
            }
        }
#endif
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI
    private static void DispatchUI(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        UI.UIEvent uiEvent = UI.UIEventCodec.Read(payload, evt.Frame, evt.Sequence);
        Events.Send(uiEvent);
        if (TryLiveNode(evt.SourceEntity) is { } node)
        {
            Events.SendTo(node, uiEvent);
        }
    }
#endif

    private static void DispatchCore(in FfiEngineEvent evt)
    {
        switch (evt.EventId)
        {
            case EngineEventId.AppQuit:
                Events.Send(new ApplicationQuitEvent());
                break;
            case EngineEventId.AppFocusGained:
                Events.Send(new ApplicationFocusEvent(true));
                break;
            case EngineEventId.AppFocusLost:
                Events.Send(new ApplicationFocusEvent(false));
                break;
            case EngineEventId.AppSuspended:
                Events.Send(new ApplicationSuspendEvent(true));
                break;
            case EngineEventId.AppResumed:
                Events.Send(new ApplicationSuspendEvent(false));
                break;
            case EngineEventId.AppLowMemory:
                Events.Send(new ApplicationLowMemoryEvent());
                break;
        }
    }

    private static void DispatchAnimation(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        switch (evt.EventId)
        {
            case EngineEventId.AnimationTag:
            {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION3D
                var reader = new ArenaSpanReader(payload);
                string tagName = reader.ReadString();
                uint count = reader.ReadU32();
                IReadOnlyDictionary<string, Animation3D.TagPayloadValue> map;
                if (count == 0)
                {
                    map = Animation3D.AnimationTagEvent.EmptyPayload;
                }
                else
                {
                    var dict = new Dictionary<string, Animation3D.TagPayloadValue>(
                        checked((int)count),
                        StringComparer.Ordinal
                    );
                    for (uint i = 0; i < count; i++)
                    {
                        string key = reader.ReadString();
                        byte kind = reader.ReadU8();
                        Animation3D.TagPayloadValue value = kind switch
                        {
                            0 => new Animation3D.TagPayloadValue.Float(reader.ReadF32()),
                            1 => new Animation3D.TagPayloadValue.Int(reader.ReadI32()),
                            2 => new Animation3D.TagPayloadValue.Bool(reader.ReadU8() != 0),
                            3 => new Animation3D.TagPayloadValue.String(reader.ReadString()),
                            4 => new Animation3D.TagPayloadValue.Vector3(
                                new System.Numerics.Vector3(reader.ReadF32(), reader.ReadF32(), reader.ReadF32())
                            ),
                            5 => new Animation3D.TagPayloadValue.AssetRef(
                                new AssetId(new Guid(reader.ReadBytes(16), bigEndian: true))
                            ),
                            _ => throw new InvalidDataException($"Unknown animation tag payload value kind {kind}."),
                        };
                        dict[key] = value;
                    }
                    map = new System.Collections.ObjectModel.ReadOnlyDictionary<string, Animation3D.TagPayloadValue>(
                        dict
                    );
                }
                var eventType =
                    evt.Phase == (byte)EngineEventPhase.Start
                        ? Animation3D.TagEventType.Enter
                        : Animation3D.TagEventType.Exit;
                Node? node = TryLiveNode(evt.SourceEntity);
                var tagEvent = new Animation3D.AnimationTagEvent(node, tagName, eventType, map);
                Events.Send(tagEvent);
                if (node is not null)
                {
                    Events.SendTo(node, tagEvent);
                }
#endif
                break;
            }
            case EngineEventId.SpriteAnimatorFinished:
            {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION2D
                var reader = new ArenaSpanReader(payload);
                var clip = new AssetId(new Guid(reader.ReadBytes(16), bigEndian: true));
                Node? node = TryLiveNode(evt.SourceEntity);
                var finished = new Animation2D.SpriteAnimatorFinishedEvent(node, clip);
                Events.Send(finished);
                if (node is not null)
                {
                    Events.SendTo(node, finished);
                }
#endif
                break;
            }
            case EngineEventId.TimelineMarker:
            {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TIMELINE
                var reader = new ArenaSpanReader(payload);
                var markerId = new Timeline.TimelineMarkerId(reader.ReadString());
                var typeId = new Timeline.MarkerTypeId(reader.ReadU32());
                bool hasBinding = reader.ReadU8() != 0;
                Timeline.TimelineBindingId? bindingId = hasBinding
                    ? new Timeline.TimelineBindingId(reader.ReadString())
                    : null;
                uint count = reader.ReadU32();
                IReadOnlyDictionary<string, string> map;
                if (count == 0)
                {
                    map = new System.Collections.ObjectModel.ReadOnlyDictionary<string, string>(
                        new Dictionary<string, string>(StringComparer.Ordinal)
                    );
                }
                else
                {
                    var dict = new Dictionary<string, string>(checked((int)count), StringComparer.Ordinal);
                    for (uint i = 0; i < count; i++)
                    {
                        string k = reader.ReadString();
                        string v = reader.ReadString();
                        dict[k] = v;
                    }
                    map = new System.Collections.ObjectModel.ReadOnlyDictionary<string, string>(dict);
                }
                var markerEvent = new Timeline.TimelineMarkerEvent(markerId, typeId, bindingId, map);
                Events.Send(markerEvent);
                if (TryLiveNode(evt.SourceEntity) is { } node)
                {
                    Events.SendTo(node, markerEvent);
                }
#endif
                break;
            }
            case EngineEventId.TimelineFinished:
            {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TIMELINE
                var reader = new ArenaSpanReader(payload);
                var timeline = new AssetId(new Guid(reader.ReadBytes(16), bigEndian: true));
                Node? node = TryLiveNode(evt.SourceEntity);
                var finished = new Timeline.TimelineFinishedEvent(node, timeline);
                Events.Send(finished);
                if (node is not null)
                {
                    Events.SendTo(node, finished);
                }
#endif
                break;
            }
        }
    }

    internal static Node? TryLiveNode(ulong entityBits)
    {
        if (entityBits == 0)
            return null;
        var node = Node.TryFromEntity(new Entity(entityBits));
        return node is not null && node.IsAlive ? node : null;
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
    /// <summary>
    /// A 2D collision as each of its nodes receives it: the source node's event, then the
    /// target node's. Either is null when its node is gone. The engine sends the target's
    /// velocity relative to the source, so the target receives it negated.
    /// </summary>
    internal static (
        global::Acacia.Engine.Physics2D.CollisionEvent2D? ForSource,
        global::Acacia.Engine.Physics2D.CollisionEvent2D? ForTarget
    ) Collisions2D(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        var contacts =
            evt.U321 == 0
                ? Array.Empty<global::Acacia.Engine.Physics2D.ContactPoint2D>()
                : DecodeContacts2D(payload, checked((int)evt.U321));
        var phase = (PhysicsEventPhase)checked((byte)evt.U320);
        var relativeVelocity = new System.Numerics.Vector2(evt.F322, evt.F323);
        Node? source = TryLiveNode(evt.SourceEntity);
        Node? target = TryLiveNode(evt.TargetEntity);
        return (
            source is null
                ? null
                : new global::Acacia.Engine.Physics2D.CollisionEvent2D(
                    source,
                    target,
                    contacts,
                    evt.F320,
                    evt.F321,
                    relativeVelocity,
                    phase
                ),
            target is null
                ? null
                : new global::Acacia.Engine.Physics2D.CollisionEvent2D(
                    target,
                    source,
                    contacts,
                    evt.F320,
                    evt.F321,
                    -relativeVelocity,
                    phase
                )
        );
    }

    private static global::Acacia.Engine.Physics2D.ContactPoint2D[] DecodeContacts2D(
        ReadOnlySpan<byte> payload,
        int count
    )
    {
        var reader = new ArenaSpanReader(payload);
        var contacts = new global::Acacia.Engine.Physics2D.ContactPoint2D[count];
        for (int i = 0; i < count; i++)
        {
            var pos = new System.Numerics.Vector2(reader.ReadF32(), reader.ReadF32());
            var normal = new System.Numerics.Vector2(reader.ReadF32(), reader.ReadF32());
            float penetration = reader.ReadF32();
            float impulse = reader.ReadF32();
            contacts[i] = new global::Acacia.Engine.Physics2D.ContactPoint2D(pos, normal, penetration, impulse);
        }
        return contacts;
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    /// <summary>
    /// A 3D collision as each of its nodes receives it: the source node's event, then the
    /// target node's. Either is null when its node is gone. The engine sends the target's
    /// velocity relative to the source, so the target receives it negated.
    /// </summary>
    internal static (
        global::Acacia.Engine.Physics3D.CollisionEvent3D? ForSource,
        global::Acacia.Engine.Physics3D.CollisionEvent3D? ForTarget
    ) Collisions3D(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        var contacts =
            evt.U321 == 0
                ? Array.Empty<global::Acacia.Engine.Physics3D.ContactPoint3D>()
                : DecodeContacts3D(payload, checked((int)evt.U321));
        var phase = (PhysicsEventPhase)checked((byte)evt.U320);
        var tangentImpulse = new System.Numerics.Vector3(evt.F321, evt.F322, evt.F323);
        var relativeVelocity = new System.Numerics.Vector3(evt.F324, evt.F325, evt.F326);
        Node? source = TryLiveNode(evt.SourceEntity);
        Node? target = TryLiveNode(evt.TargetEntity);
        return (
            source is null
                ? null
                : new global::Acacia.Engine.Physics3D.CollisionEvent3D(
                    source,
                    target,
                    contacts,
                    evt.F320,
                    tangentImpulse,
                    relativeVelocity,
                    phase
                ),
            target is null
                ? null
                : new global::Acacia.Engine.Physics3D.CollisionEvent3D(
                    target,
                    source,
                    contacts,
                    evt.F320,
                    tangentImpulse,
                    -relativeVelocity,
                    phase
                )
        );
    }

    private static global::Acacia.Engine.Physics3D.ContactPoint3D[] DecodeContacts3D(
        ReadOnlySpan<byte> payload,
        int count
    )
    {
        var reader = new ArenaSpanReader(payload);
        var contacts = new global::Acacia.Engine.Physics3D.ContactPoint3D[count];
        for (int i = 0; i < count; i++)
        {
            var pos = new System.Numerics.Vector3(reader.ReadF32(), reader.ReadF32(), reader.ReadF32());
            var normal = new System.Numerics.Vector3(reader.ReadF32(), reader.ReadF32(), reader.ReadF32());
            float penetration = reader.ReadF32();
            float impulse = reader.ReadF32();
            contacts[i] = new global::Acacia.Engine.Physics3D.ContactPoint3D(pos, normal, penetration, impulse);
        }
        return contacts;
    }
#endif
}
