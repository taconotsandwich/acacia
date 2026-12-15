using System;
using System.Buffers;
using System.Buffers.Binary;
using System.Runtime.InteropServices;
using System.Threading;

namespace Acacia.Engine;

internal static class EngineEventDispatcher
{
    internal const uint DrainFlagAdvanceCursor = 1u << 0;
    internal const uint DrainFlagAllowUIProxy = 1u << 1;

    internal const uint BatchStatusInvalidCursor = 1u << 0;
    internal const uint BatchStatusCursorOverrun = 1u << 1;
    internal const uint BatchStatusInsufficientBuffer = 1u << 2;

    private const int DefaultEventCapacity = 256;
    private const int DefaultArenaCapacity = 4096;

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
            ref context);
        Events.Swap();
        context.ThrowFailures();
    }

    internal static void DrainAndDispatch(uint domainMask) =>
        DrainAndDispatch(domainMask, shouldStop: null, stopState: 0);

    internal static void DrainAndDispatch(
        uint domainMask,
        Func<ulong, bool>? shouldStop,
        ulong stopState)
    {
        DispatchContext context = default;
        DrainAndDispatchCore(
            domainMask,
            allowMissingQueue: true,
            standaloneNet: false,
            shouldStop,
            stopState,
            ref context);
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
            ref context);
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
        IntPtr outInfo)
    {
        IntPtr export = Volatile.Read(ref _standaloneEventsDrainExport);
        if (export == IntPtr.Zero)
        {
            IntPtr handle = NativeLibraryResolver.GetAuthenticatedNetLibraryHandle();
            if (!NativeLibrary.TryGetExport(handle, "acacia_events_drain", out export))
                throw new EntryPointNotFoundException(
                    "Loaded acacia_net library is missing 'acacia_events_drain'.");
            Volatile.Write(ref _standaloneEventsDrainExport, export);
        }
        var fn = (delegate* unmanaged[Cdecl]<
            uint, ulong, ulong, uint, IntPtr, int, IntPtr, int, IntPtr, int>)export;
        return (StatusCode)fn(
            domainMask,
            entityFilter,
            cursor,
            flags,
            outEvents,
            eventCapacity,
            outArena,
            arenaCapacity,
            outInfo);
    }
#endif

    private static unsafe void DrainAndDispatchCore(
        uint domainMask,
        bool allowMissingQueue,
        bool standaloneNet,
        Func<ulong, bool>? shouldStop,
        ulong stopState,
        ref DispatchContext context)
    {
        FfiEngineEvent[] events = ArrayPool<FfiEngineEvent>.Shared.Rent(DefaultEventCapacity);
        byte[] arena = ArrayPool<byte>.Shared.Rent(DefaultArenaCapacity);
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
                            (IntPtr)(&info));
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
                            (IntPtr)(&info));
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
                    ArrayPool<FfiEngineEvent>.Shared.Return(events);
                    ArrayPool<byte>.Shared.Return(arena);
                    events = ArrayPool<FfiEngineEvent>.Shared.Rent(neededEvents);
                    arena = ArrayPool<byte>.Shared.Rent(neededArena);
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
            ArrayPool<FfiEngineEvent>.Shared.Return(events);
            ArrayPool<byte>.Shared.Return(arena);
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
        ref DispatchContext context)
    {
        return DispatchBatchCore(records.AsSpan(0, count), arena, shouldStop, stopState, ref context);
    }

    private static bool DispatchBatchCore(
        ReadOnlySpan<FfiEngineEvent> records,
        byte[] arena,
        Func<ulong, bool>? shouldStop,
        ulong stopState,
        ref DispatchContext context)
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
            ReadOnlySpan<byte> payload = length == 0
                ? ReadOnlySpan<byte>.Empty
                : arena.AsSpan(offset, length);
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
            if ((evt.EventId & 0xFF00) == EngineEventBlock.Input)
            {
                if (!inputSession.HasEnded)
                {
                    DispatchInput(in evt, arena, offset, length, payload);
                }
                if (shouldStop is not null && shouldStop(stopState)) return true;
                continue;
            }
#endif
            DispatchRecord(in evt, payload, audioGeneration, ref context);
            if (shouldStop is not null && shouldStop(stopState)) return true;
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
        ref DispatchContext context)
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
        ReadOnlySpan<byte> payload)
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
                var contacts = evt.U321 == 0
                    ? Array.Empty<ContactPoint2D>()
                    : DecodeContacts2D(payload, checked((int)evt.U321));
                var phase = (PhysicsEventPhase)checked((byte)evt.U320);
                Node? nodeA = TryLiveNode(evt.SourceEntity);
                Node? nodeB = TryLiveNode(evt.TargetEntity);
                if (nodeA is not null)
                {
                    Events.SendTo(nodeA, new CollisionEvent2D(nodeA, nodeB, contacts, evt.F320, evt.F321, phase));
                }
                if (nodeB is not null)
                {
                    Events.SendTo(nodeB, new CollisionEvent2D(nodeB, nodeA, contacts, evt.F320, evt.F321, phase));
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
                    Events.SendTo(nodeA, new TriggerEvent2D(nodeA, nodeB, phase));
                }
                if (nodeB is not null)
                {
                    Events.SendTo(nodeB, new TriggerEvent2D(nodeB, nodeA, phase));
                }
                break;
            }
            case EngineEventId.Physics2DJointBroken:
            {
                Events.Send(new JointBrokenEvent2D(
                    TryLiveNode(evt.SourceEntity),
                    TryLiveNode(evt.TargetEntity),
                    TryLiveNode(evt.U64Aux),
                    evt.F320,
                    evt.F321));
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
                var contacts = evt.U321 == 0
                    ? Array.Empty<ContactPoint3D>()
                    : DecodeContacts3D(payload, checked((int)evt.U321));
                var phase = (PhysicsEventPhase)checked((byte)evt.U320);
                Node? nodeA = TryLiveNode(evt.SourceEntity);
                Node? nodeB = TryLiveNode(evt.TargetEntity);
                if (nodeA is not null)
                {
                    Events.SendTo(nodeA, new CollisionEvent3D(nodeA, nodeB, contacts, evt.F320, phase));
                }
                if (nodeB is not null)
                {
                    Events.SendTo(nodeB, new CollisionEvent3D(nodeB, nodeA, contacts, evt.F320, phase));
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
                    Events.SendTo(nodeA, new TriggerEvent3D(nodeA, nodeB, phase));
                }
                if (nodeB is not null)
                {
                    Events.SendTo(nodeB, new TriggerEvent3D(nodeB, nodeA, phase));
                }
                break;
            }
            case EngineEventId.Physics3DJointBroken:
            {
                Events.Send(new JointBrokenEvent3D(
                    TryLiveNode(evt.SourceEntity),
                    TryLiveNode(evt.TargetEntity),
                    TryLiveNode(evt.U64Aux),
                    evt.F320,
                    evt.F321));
                break;
            }
        }
#endif
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI
    private static void DispatchUI(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        UI.UIActionEvent action = UI.UIWire.ReadEngineUIEvent(payload, evt.Frame, evt.Sequence);
        Events.Send(action);
        if (TryLiveNode(evt.SourceEntity) is { } node)
        {
            Events.SendTo(node, action);
        }
    }

    internal static unsafe UI.UIActionBatch ReadUIActions(ulong canvasEntityBits, UI.UIActionCursor cursor)
    {
        FfiEngineEvent[] events = ArrayPool<FfiEngineEvent>.Shared.Rent(DefaultEventCapacity);
        byte[] arena = ArrayPool<byte>.Shared.Rent(DefaultArenaCapacity);
        try
        {
            ulong queryCursor = cursor.Value;
            ulong firstCursor = cursor.Value;
            ulong lastNextCursor = cursor.Value;
            bool haveFirst = false;
            var list = System.Collections.Immutable.ImmutableArray.CreateBuilder<UI.UIActionEvent>();

            while (true)
            {
                FfiEngineEventBatchInfo info = default;
                fixed (FfiEngineEvent* eventPtr = events)
                fixed (byte* arenaPtr = arena)
                {
                    StatusCode status = NativeMethods.acacia_events_drain(
                        EngineEventBlock.UIMask,
                        canvasEntityBits,
                        queryCursor,
                        DrainFlagAllowUIProxy,
                        (IntPtr)eventPtr,
                        events.Length,
                        (IntPtr)arenaPtr,
                        arena.Length,
                        (IntPtr)(&info));
                    if (status != StatusCode.Ok)
                    {
                        throw new InvalidOperationException(
                            NativeErrors.Describe("Failed to read UI actions", status));
                    }
                }

                if ((info.StatusFlags & BatchStatusInvalidCursor) != 0)
                {
                    return new UI.UIActionBatch(
                        cursor,
                        cursor,
                        UI.UIActionReadError.InvalidCursor.Instance,
                        System.Collections.Immutable.ImmutableArray<UI.UIActionEvent>.Empty);
                }

                if ((info.StatusFlags & BatchStatusCursorOverrun) != 0)
                {
                    return new UI.UIActionBatch(
                        new UI.UIActionCursor(info.FirstCursor),
                        new UI.UIActionCursor(info.NextCursor),
                        new UI.UIActionReadError.CursorOverrun(
                            new UI.UIActionCursor(info.OldestAvailable),
                            info.OldestFrame),
                        System.Collections.Immutable.ImmutableArray<UI.UIActionEvent>.Empty);
                }

                if ((info.StatusFlags & BatchStatusInsufficientBuffer) != 0 && info.ReadCount == 0)
                {
                    int neededEvents = Math.Max(events.Length * 2, (int)Math.Min(info.TotalAvailable, int.MaxValue));
                    int neededArena = Math.Max(arena.Length * 2, (int)Math.Min(info.ArenaWritten, int.MaxValue));
                    ArrayPool<FfiEngineEvent>.Shared.Return(events);
                    ArrayPool<byte>.Shared.Return(arena);
                    events = ArrayPool<FfiEngineEvent>.Shared.Rent(neededEvents);
                    arena = ArrayPool<byte>.Shared.Rent(neededArena);
                    continue;
                }

                if (!haveFirst)
                {
                    firstCursor = info.FirstCursor;
                    haveFirst = true;
                }
                lastNextCursor = info.NextCursor;

                int count = checked((int)info.ReadCount);
                for (int i = 0; i < count; i++)
                {
                    ref readonly FfiEngineEvent evt = ref events[i];
                    if (evt.EventId < EngineEventBlock.UI || evt.EventId >= EngineEventBlock.UI + 0x0100)
                        continue;
                    int offset = checked((int)evt.PayloadOffset);
                    int length = checked((int)evt.PayloadLen);
                    ReadOnlySpan<byte> payload = length == 0
                        ? ReadOnlySpan<byte>.Empty
                        : arena.AsSpan(offset, length);
                    list.Add(UI.UIWire.ReadEngineUIEvent(payload, evt.Frame, evt.Sequence));
                }

                if (info.ReadCount >= info.TotalAvailable)
                    break;

                queryCursor = info.NextCursor;
            }

            return new UI.UIActionBatch(
                new UI.UIActionCursor(firstCursor),
                new UI.UIActionCursor(lastNextCursor),
                null,
                list.ToImmutable());
        }
        finally
        {
            ArrayPool<FfiEngineEvent>.Shared.Return(events);
            ArrayPool<byte>.Shared.Return(arena);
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
                        StringComparer.Ordinal);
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
                            4 => new Animation3D.TagPayloadValue.Vec3(
                                new System.Numerics.Vector3(
                                    reader.ReadF32(),
                                    reader.ReadF32(),
                                    reader.ReadF32())),
                            5 => new Animation3D.TagPayloadValue.AssetRef(
                                new AssetId(new Guid(reader.ReadBytes(16), bigEndian: true))),
                            _ => throw new InvalidDataException($"Unknown animation tag payload value kind {kind}."),
                        };
                        dict[key] = value;
                    }
                    map = new System.Collections.ObjectModel.ReadOnlyDictionary<string, Animation3D.TagPayloadValue>(
                        dict);
                }
                var eventType = evt.Phase == (byte)EngineEventPhase.Start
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
            case EngineEventId.Animator2DFinished:
            {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_ANIMATION2D
                var reader = new ArenaSpanReader(payload);
                var clip = new AssetId(new Guid(reader.ReadBytes(16), bigEndian: true));
                Node? node = TryLiveNode(evt.SourceEntity);
                var finished = new Animation2D.Animator2DFinishedEvent(node, clip);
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
                        new Dictionary<string, string>(StringComparer.Ordinal));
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
        var node = Node.TryFromEntity(new Entity { Bits = entityBits });
        return node is not null && node.IsAlive ? node : null;
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
    private static ContactPoint2D[] DecodeContacts2D(ReadOnlySpan<byte> payload, int count)
    {
        var reader = new ArenaSpanReader(payload);
        var contacts = new ContactPoint2D[count];
        for (int i = 0; i < count; i++)
        {
            var pos = new System.Numerics.Vector2(reader.ReadF32(), reader.ReadF32());
            var normal = new System.Numerics.Vector2(reader.ReadF32(), reader.ReadF32());
            float penetration = reader.ReadF32();
            float impulse = reader.ReadF32();
            contacts[i] = new ContactPoint2D(pos, normal, penetration, impulse);
        }
        return contacts;
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    private static ContactPoint3D[] DecodeContacts3D(ReadOnlySpan<byte> payload, int count)
    {
        var reader = new ArenaSpanReader(payload);
        var contacts = new ContactPoint3D[count];
        for (int i = 0; i < count; i++)
        {
            var pos = new System.Numerics.Vector3(reader.ReadF32(), reader.ReadF32(), reader.ReadF32());
            var normal = new System.Numerics.Vector3(reader.ReadF32(), reader.ReadF32(), reader.ReadF32());
            float penetration = reader.ReadF32();
            float impulse = reader.ReadF32();
            contacts[i] = new ContactPoint3D(pos, normal, penetration, impulse);
        }
        return contacts;
    }
#endif
}

internal ref struct ArenaSpanReader
{
    private ReadOnlySpan<byte> _bytes;

    internal ArenaSpanReader(ReadOnlySpan<byte> bytes) => _bytes = bytes;

    internal readonly int Remaining => _bytes.Length;

    internal byte ReadU8()
    {
        byte v = _bytes[0];
        _bytes = _bytes[1..];
        return v;
    }

    internal ushort ReadU16()
    {
        ushort v = BinaryPrimitives.ReadUInt16LittleEndian(_bytes);
        _bytes = _bytes[2..];
        return v;
    }

    internal uint ReadU32()
    {
        uint v = BinaryPrimitives.ReadUInt32LittleEndian(_bytes);
        _bytes = _bytes[4..];
        return v;
    }

    internal int ReadI32()
    {
        int v = BinaryPrimitives.ReadInt32LittleEndian(_bytes);
        _bytes = _bytes[4..];
        return v;
    }

    internal ulong ReadU64()
    {
        ulong v = BinaryPrimitives.ReadUInt64LittleEndian(_bytes);
        _bytes = _bytes[8..];
        return v;
    }

    internal long ReadI64()
    {
        long v = BinaryPrimitives.ReadInt64LittleEndian(_bytes);
        _bytes = _bytes[8..];
        return v;
    }

    internal float ReadF32()
    {
        float v = BinaryPrimitives.ReadSingleLittleEndian(_bytes);
        _bytes = _bytes[4..];
        return v;
    }

    internal double ReadF64()
    {
        double v = BinaryPrimitives.ReadDoubleLittleEndian(_bytes);
        _bytes = _bytes[8..];
        return v;
    }

    internal ReadOnlySpan<byte> ReadRaw()
    {
        int len = checked((int)ReadU32());
        ReadOnlySpan<byte> slice = _bytes[..len];
        _bytes = _bytes[len..];
        return slice;
    }

    internal string ReadString()
    {
        ReadOnlySpan<byte> raw = ReadRaw();
        return raw.IsEmpty ? string.Empty : RuntimeReferenceGuards.StrictUtf8.GetString(raw);
    }

    internal ReadOnlySpan<byte> ReadBytes(int count)
    {
        ReadOnlySpan<byte> slice = _bytes[..count];
        _bytes = _bytes[count..];
        return slice;
    }
}
