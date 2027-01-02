using Acacia.Engine.CompilerServices;
using Acacia.Engine.Particles;
using Acacia.Engine.Particles2D;
using Acacia.Engine.Particles3D;
using Acacia.Engine.Physics2D;
using Acacia.Engine.Physics3D;
using Xunit;
using static global::Acacia.Engine.Events;
using EventBus_OtherEvent = global::Acacia.Engine.EventBus<Acacia.Engine.Tests.OtherEvent>;
using EventBus_ReferenceEvent = global::Acacia.Engine.EventBus<Acacia.Engine.Tests.ReferenceEvent>;
using EventBus_TestEvent = global::Acacia.Engine.EventBus<Acacia.Engine.Tests.TestEvent>;

namespace Acacia.Engine.Tests;

[Collection("ContinuationScheduler")]
public class EventTests : IDisposable
{
    public void Dispose()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
    }

    public EventTests()
    {
        // Clear state between tests
        Events.ClearForTests();
        EventBus_TestEvent.Clear();
        EventBus_OtherEvent.Clear();
        EventBus_ReferenceEvent.Clear();
        AcaciaScript.Current = null;
    }

    [Fact]
    public void Send_Then_Swap_Then_Read()
    {
        Send(new TestEvent { Value = 42 });
        Swap();
        var events = Read<TestEvent>();
        Assert.Equal(1, events.Count);
        Assert.Equal(42, events[0].Value);
    }

    [Fact]
    public void Read_Before_Swap_Returns_Empty()
    {
        Send(new TestEvent { Value = 1 });
        var events = Read<TestEvent>();
        Assert.Equal(0, events.Count);
    }

    [Fact]
    public void Swap_Clears_Back_Buffer()
    {
        Send(new TestEvent { Value = 1 });
        Swap();
        Swap();
        var events = Read<TestEvent>();
        Assert.Equal(0, events.Count);
    }

    [Fact]
    public void Multiple_Events_Same_Frame()
    {
        Send(new TestEvent { Value = 1 });
        Send(new TestEvent { Value = 2 });
        Send(new TestEvent { Value = 3 });
        Swap();
        var events = Read<TestEvent>();
        Assert.Equal(3, events.Count);
    }

    [Fact]
    public void PlayExitClearsEventPayloadsWithoutDispatchingUserHandlers()
    {
        Send(new OtherEvent { Name = "readable-before-exit" });
        Swap();

        var preExitHandler = new TestEventHandler();
        Send(new TestEvent { Value = 41 });

        PlayModeRuntime.InvokeExit();

        Assert.Equal(0, preExitHandler.Count);
        Assert.Equal(0, Read<OtherEvent>().Count);
        Assert.Equal(0, Read<TestEvent>().Count);

        var postExitHandler = new TestEventHandler();
        Send(new TestEvent { Value = 42 });
        Swap();

        Assert.Equal(0, preExitHandler.Count);
        Assert.Equal(1, postExitHandler.Count);
        Assert.Equal(42, postExitHandler.LastValue);
        Assert.Equal(1, Read<TestEvent>().Count);
        Assert.Equal(42, Read<TestEvent>()[0].Value);
    }

    [Fact]
    public void Different_Event_Types_Independent()
    {
        Send(new TestEvent { Value = 10 });
        Send(new OtherEvent { Name = "hello" });
        Swap();
        Assert.Equal(1, Read<TestEvent>().Count);
        Assert.Equal(1, Read<OtherEvent>().Count);
    }

    [Fact]
    public void Double_Buffer_Semantics()
    {
        Send(new TestEvent { Value = 1 });
        Swap();
        Send(new TestEvent { Value = 2 });

        // Frame 1's events are readable
        var frame1 = Read<TestEvent>();
        Assert.Equal(1, frame1.Count);
        Assert.Equal(1, frame1[0].Value);

        // Swap to frame 2
        Swap();
        var frame2 = Read<TestEvent>();
        Assert.Equal(1, frame2.Count);
        Assert.Equal(2, frame2[0].Value);
    }

    [Fact]
    public void Swap_Dispatches_To_IHandle_Implementations()
    {
        var handler = new TestEventHandler();

        Send(new TestEvent { Value = 42 });
        Swap();

        Assert.Equal(1, handler.Count);
        Assert.Equal(42, handler.LastValue);
        Assert.True(handler.SawCurrent);
        Assert.Null(AcaciaScript.Current);
    }

    [Fact]
    public void Swap_Restores_Current_After_Handler_Exception()
    {
        _ = new ThrowingEventHandler();
        Send(new TestEvent { Value = 42 });

        Assert.Throws<InvalidOperationException>(Swap);
        Assert.Null(AcaciaScript.Current);
    }

    [Fact]
    public void Swap_Skips_Disabled_IHandle_Implementations()
    {
        var handler = new TestEventHandler { Enabled = false };

        Send(new TestEvent { Value = 42 });
        Swap();

        Assert.Equal(0, handler.Count);
    }

    [Fact]
    public void SendTo_Dispatches_Only_To_Target_And_Is_Not_Globally_Readable()
    {
        var target = new TestEventHandler();
        var other = new TestEventHandler();

        Events.SendTo(target, new TestEvent { Value = 7 });
        Swap();

        Assert.Equal(1, target.Count);
        Assert.Equal(7, target.LastValue);
        Assert.True(target.SawCurrent);
        Assert.Equal(0, other.Count);
        Assert.Null(AcaciaScript.Current);

        var events = Read<TestEvent>();
        Assert.Equal(0, events.Count);
    }

    [Fact]
    public void SendTo_Script_Skips_Disabled_Target()
    {
        var target = new TestEventHandler { Enabled = false };

        Events.SendTo(target, new TestEvent { Value = 7 });
        Swap();

        Assert.Equal(0, target.Count);
    }

    [Fact]
    public void SendTo_Script_RejectsNullTarget()
    {
        Assert.Throws<ArgumentNullException>(() =>
            Events.SendTo<TestEvent>((AcaciaScript)null!, new TestEvent { Value = 1 })
        );
        Assert.Throws<ArgumentNullException>(() =>
            EventBus_TestEvent.SendTo((AcaciaScript)null!, new TestEvent { Value = 1 })
        );
    }

    // Node-target dispatch (entity bits -> ScriptLookup.GetScripts -> DispatchTo)
    // is exercised end-to-end at the native FFI layer, where a real world binds
    // the target entity's script slots: see the `collect_handles` round-trip and
    // ordering tests in
    // crates/acacia-scripting-ffi/src/ffi/script/tests.rs. A bare `dotnet test`
    // process has no bound world, so `GetScripts` finds nothing here; the former
    // store-backed managed variants of these two cases have moved to Rust.

    [Fact]
    public void SendTo_Node_RejectsEmptyInternalTarget()
    {
        var targetNode = new Node(default);

        Assert.Throws<InvalidEntityException>(() =>
            EventBus_TestEvent.SendTo(targetNode, new TestEvent { Value = 11 })
        );
    }

    [Fact]
    public void ReadFor_ReturnsNodeTargetedEventsAfterSwapWithoutConsuming()
    {
        Entity targetEntity = new((1UL << 32) | 7UL);
        Entity otherEntity = new((1UL << 32) | 8UL);
        var targetNode = new Node(targetEntity);
        var otherNode = new Node(otherEntity);

        EntityFrameCache.Begin();
        try
        {
            EntityFrameCache.StoreAlive(targetEntity, true);
            EntityFrameCache.StoreAlive(otherEntity, true);

            Events.SendTo(targetNode, new TestEvent { Value = 10 });
            Events.SendTo(targetNode, new TestEvent { Value = 20 });
            Events.SendTo(otherNode, new TestEvent { Value = 30 });

            Assert.Equal(0, Events.ReadFor<TestEvent>(targetNode).Count);

            Swap();

            Assert.Equal(0, Read<TestEvent>().Count);
            var first = Events.ReadFor<TestEvent>(targetNode);
            var second = Events.ReadFor<TestEvent>(targetNode);
            Assert.Equal(2, first.Count);
            Assert.Equal(10, first[0].Value);
            Assert.Equal(20, first[1].Value);
            Assert.Equal(2, second.Count);
            Assert.Equal(1, Events.ReadFor<TestEvent>(otherNode).Count);
            Assert.Equal(30, Events.ReadFor<TestEvent>(otherNode)[0].Value);

            Swap();
            Assert.Equal(0, Events.ReadFor<TestEvent>(targetNode).Count);
            Assert.Equal(0, Events.ReadFor<TestEvent>(otherNode).Count);
        }
        finally
        {
            EntityFrameCache.End();
        }
    }

    [Fact]
    public void ReadFor_EntityRemovalClearsQueueAndReusedIndexNeverSeesOldEvents()
    {
        Entity firstEntity = new((1UL << 32) | 42UL);
        Entity reusedEntity = new((2UL << 32) | 42UL);
        var firstNode = new Node(firstEntity);
        var reusedNode = new Node(reusedEntity);

        EntityFrameCache.Begin();
        try
        {
            EntityFrameCache.StoreAlive(firstEntity, true);
            EntityFrameCache.StoreAlive(reusedEntity, true);

            Events.SendTo(firstNode, new TestEvent { Value = 5 });
            Swap();
            Events.SendTo(firstNode, new TestEvent { Value = 6 });
            Assert.Equal(1, Events.ReadFor<TestEvent>(firstNode).Count);

            ScriptBridge.InvokeEntityDestroyed(firstEntity.Bits);
            Assert.Equal(0, Events.ReadFor<TestEvent>(firstNode).Count);
            Assert.Equal(0, Events.ReadFor<TestEvent>(reusedNode).Count);

            Swap();
            Assert.Equal(0, Events.ReadFor<TestEvent>(firstNode).Count);
            Assert.Equal(0, Events.ReadFor<TestEvent>(reusedNode).Count);
        }
        finally
        {
            EntityFrameCache.End();
        }
    }

    [Fact]
    public void ReadFor_ReusesPooledListsAcrossSwapsWithoutLeakingStaleEvents()
    {
        Entity firstEntity = new((1UL << 32) | 51UL);
        Entity secondEntity = new((1UL << 32) | 52UL);
        var firstNode = new Node(firstEntity);
        var secondNode = new Node(secondEntity);

        EntityFrameCache.Begin();
        try
        {
            EntityFrameCache.StoreAlive(firstEntity, true);
            EntityFrameCache.StoreAlive(secondEntity, true);

            Events.SendTo(firstNode, new TestEvent { Value = 10 });
            Events.SendTo(secondNode, new TestEvent { Value = 20 });
            Swap();
            Assert.Equal(0, EventBus<TestEvent>.PooledListCountForTests);
            Assert.Equal(1, Events.ReadFor<TestEvent>(firstNode).Count);
            Assert.Equal(1, Events.ReadFor<TestEvent>(secondNode).Count);

            // Next swap recycles both entity lists into the pool, then pops one for firstNode.
            Events.SendTo(firstNode, new TestEvent { Value = 30 });
            Swap();
            Assert.Equal(1, EventBus<TestEvent>.PooledListCountForTests);
            var reused = Events.ReadFor<TestEvent>(firstNode);
            Assert.Equal(1, reused.Count);
            Assert.Equal(30, reused[0].Value);
            Assert.Equal(0, Events.ReadFor<TestEvent>(secondNode).Count);

            // Removing an entity retires its list without clearing active spans until the next swap.
            Events.RemoveEntity(firstEntity.Bits);
            Assert.Equal(1, EventBus<TestEvent>.PooledListCountForTests);
            Assert.Equal(0, Events.ReadFor<TestEvent>(firstNode).Count);
            Swap();
            Assert.Equal(2, EventBus<TestEvent>.PooledListCountForTests);
        }
        finally
        {
            EntityFrameCache.End();
        }
    }

    [Fact]
    public void ReadFor_DestroyingNodeMidIteration_PreservesRemainingClassEventsUntilNextSwap()
    {
        Entity targetEntity = new((1UL << 32) | 61UL);
        var targetNode = new Node(targetEntity);
        var first = new ReferenceEvent { Name = "first" };
        var second = new ReferenceEvent { Name = "second" };
        var third = new ReferenceEvent { Name = "third" };

        EntityFrameCache.Begin();
        try
        {
            EntityFrameCache.StoreAlive(targetEntity, true);

            Events.SendTo(targetNode, first);
            Events.SendTo(targetNode, second);
            Events.SendTo(targetNode, third);
            Swap();

            var seen = new List<ReferenceEvent>();
            foreach (ReferenceEvent item in Events.ReadFor<ReferenceEvent>(targetNode))
            {
                Assert.NotNull(item);
                seen.Add(item);
                if (seen.Count == 1)
                {
                    ScriptBridge.InvokeEntityDestroyed(targetEntity.Bits);
                    Assert.Equal(0, Events.ReadFor<ReferenceEvent>(targetNode).Count);
                }
            }

            Assert.Equal(3, seen.Count);
            Assert.Same(first, seen[0]);
            Assert.Same(second, seen[1]);
            Assert.Same(third, seen[2]);
            Assert.Equal(["first", "second", "third"], seen.Select(e => e.Name));

            Swap();
            Assert.Equal(1, EventBus<ReferenceEvent>.PooledListCountForTests);
        }
        finally
        {
            EntityFrameCache.End();
        }
    }

    [Fact]
    public void ReadFor_RejectsNullAndReturnsEmptyForDestroyedOrEmptyNode()
    {
        Assert.Throws<ArgumentNullException>(() => Events.ReadFor<TestEvent>(null!));
        Assert.Equal(0, Events.ReadFor<TestEvent>(new Node(default)).Count);

        Entity deadEntity = new((1UL << 32) | 99UL);
        EntityFrameCache.Begin();
        try
        {
            EntityFrameCache.StoreAlive(deadEntity, false);
            Assert.Equal(0, Events.ReadFor<TestEvent>(new Node(deadEntity)).Count);
        }
        finally
        {
            EntityFrameCache.End();
        }
    }

    [Fact]
    public void Read_Into_A_Short_Buffer_Returns_Every_Event_There_Was()
    {
        Send(new TestEvent { Value = 1 });
        Send(new TestEvent { Value = 2 });
        Swap();

        Span<TestEvent> buffer = stackalloc TestEvent[1];
        int count = Read(buffer);

        Assert.Equal(2, count);
        Assert.Equal(1, buffer[0].Value);
    }

    [Fact]
    public void Read_Copies_All_Available_Events_When_Buffer_Has_Capacity()
    {
        Send(new TestEvent { Value = 1 });
        Send(new TestEvent { Value = 2 });
        Swap();

        Span<TestEvent> buffer = stackalloc TestEvent[4];
        int count = Read(buffer);

        Assert.Equal(2, count);
        Assert.Equal(1, buffer[0].Value);
        Assert.Equal(2, buffer[1].Value);
        Assert.Equal(0, buffer[2].Value);
    }

    [Fact]
    public void EventStream_AsSpan_Exposes_Current_Read_Frame()
    {
        Send(new TestEvent { Value = 5 });
        Send(new TestEvent { Value = 8 });
        Swap();

        var span = Read<TestEvent>().AsSpan();

        Assert.Equal(2, span.Length);
        Assert.Equal(5, span[0].Value);
        Assert.Equal(8, span[1].Value);
    }

    [Fact]
    public void ParticleDeathEvents_Dispatch_From_EngineEvents()
    {
        EngineEventDispatcher.DispatchBatch(
            new[]
            {
                new FfiEngineEvent
                {
                    EventId = EngineEventId.ParticleDeath3D,
                    Phase = (byte)EngineEventPhase.End,
                    F320 = 1f,
                    F321 = 2f,
                    F322 = 3f,
                    F323 = 4f,
                    F324 = 5f,
                    F325 = 6f,
                    F326 = 0.25f,
                },
                new FfiEngineEvent
                {
                    EventId = EngineEventId.ParticleDeath2D,
                    Phase = (byte)EngineEventPhase.End,
                    F320 = 7f,
                    F321 = 8f,
                    F323 = 9f,
                    F324 = 10f,
                    F326 = 0.5f,
                },
            },
            ReadOnlySpan<byte>.Empty
        );

        Swap();

        var events = Read<ParticleDeathEvent3D>();
        Assert.Equal(1, events.Count);
        Assert.Null(events[0].Emitter);
        Assert.Equal(new System.Numerics.Vector3(1f, 2f, 3f), events[0].Position);
        Assert.Equal(new System.Numerics.Vector3(4f, 5f, 6f), events[0].Velocity);
        Assert.Equal(0.25f, events[0].Lifetime);

        var events2D = Read<ParticleDeathEvent2D>();
        Assert.Equal(1, events2D.Count);
        Assert.Equal(new System.Numerics.Vector2(7f, 8f), events2D[0].Position);
        Assert.Equal(new System.Numerics.Vector2(9f, 10f), events2D[0].Velocity);
        Assert.Equal(0.5f, events2D[0].Lifetime);
    }

    [Fact]
    public void ParticleCollisionEvents_Dispatch_From_EngineEvents()
    {
        EngineEventDispatcher.DispatchBatch(
            new[]
            {
                new FfiEngineEvent
                {
                    EventId = EngineEventId.ParticleCollision3D,
                    Phase = (byte)EngineEventPhase.End,
                    F320 = 1f,
                    F321 = 2f,
                    F322 = 3f,
                    F323 = 0f,
                    F324 = 1f,
                    F325 = 0f,
                },
                new FfiEngineEvent
                {
                    EventId = EngineEventId.ParticleCollision2D,
                    Phase = (byte)EngineEventPhase.End,
                    F320 = 4f,
                    F321 = 5f,
                    F323 = 1f,
                    F324 = 0f,
                },
            },
            ReadOnlySpan<byte>.Empty
        );

        Swap();

        var events = Read<ParticleCollisionEvent3D>();
        Assert.Equal(1, events.Count);
        Assert.Equal(new System.Numerics.Vector3(1f, 2f, 3f), events[0].Position);
        Assert.Equal(new System.Numerics.Vector3(0f, 1f, 0f), events[0].Normal);
        Assert.Null(events[0].CollidedNode);
        Assert.Null(events[0].Emitter);

        var events2D = Read<ParticleCollisionEvent2D>();
        Assert.Equal(1, events2D.Count);
        Assert.Equal(new System.Numerics.Vector2(4f, 5f), events2D[0].Position);
        Assert.Equal(new System.Numerics.Vector2(1f, 0f), events2D[0].Normal);
    }

    [Fact]
    public void ParticleFinishedEvents_Dispatch_By_Dimension()
    {
        EngineEventDispatcher.DispatchBatch(
            new[]
            {
                new FfiEngineEvent { EventId = EngineEventId.ParticleFinished3D, Phase = (byte)EngineEventPhase.End },
                new FfiEngineEvent { EventId = EngineEventId.ParticleFinished2D, Phase = (byte)EngineEventPhase.End },
                new FfiEngineEvent { EventId = EngineEventId.ParticleFinished2D, Phase = (byte)EngineEventPhase.End },
            },
            ReadOnlySpan<byte>.Empty
        );

        Swap();

        Assert.Equal(1, Read<ParticleSystemFinishedEvent3D>().Count);
        Assert.Equal(2, Read<ParticleSystemFinishedEvent2D>().Count);
        Assert.Null(Read<ParticleSystemFinishedEvent2D>()[0].Emitter);
    }

    [Fact]
    public void ParticleEvents_Of_Another_Dimension_Are_Rejected()
    {
        Assert.Throws<InvalidOperationException>(() =>
            Particles2D.ParticleEventDispatcher2D.DispatchEngineEvent(
                new FfiEngineEvent { EventId = EngineEventId.ParticleFinished3D, Phase = (byte)EngineEventPhase.End }
            )
        );
        Assert.Throws<InvalidOperationException>(() =>
            Particles3D.ParticleEventDispatcher3D.DispatchEngineEvent(
                new FfiEngineEvent { EventId = EngineEventId.ParticleFinished2D, Phase = (byte)EngineEventPhase.End }
            )
        );
        Assert.Throws<InvalidOperationException>(() =>
            Particles.ParticleEventDispatcher.DispatchEngineEvent(
                new FfiEngineEvent { EventId = 0x08FF, Phase = (byte)EngineEventPhase.End }
            )
        );
    }

    [Fact]
    public void ReferenceEvents_AreReadableAndDispatched()
    {
        var handler = new ReferenceEventHandler();
        var sent = new ReferenceEvent { Name = "ui-click" };

        Send(sent);
        Swap();

        var events = Read<ReferenceEvent>();
        Assert.Equal(1, events.Count);
        Assert.Same(sent, events[0]);
        Assert.Equal(1, handler.Count);
        Assert.Same(sent, handler.LastEvent);
    }

    [Fact]
    public void Read_Stream_Is_Foreachable()
    {
        Send(new TestEvent { Value = 1 });
        Send(new TestEvent { Value = 2 });
        Swap();

        int sum = 0;
        foreach (var e in Read<TestEvent>())
            sum += e.Value;

        Assert.Equal(3, sum);
    }

    [Fact]
    public void CoreDomainEvents_Dispatch_Through_EngineEventDispatcher()
    {
        EngineEventDispatcher.DispatchBatch(
            [
                new FfiEngineEvent { EventId = EngineEventId.AppFocusGained, Phase = (byte)EngineEventPhase.End },
                new FfiEngineEvent { EventId = EngineEventId.AppFocusLost, Phase = (byte)EngineEventPhase.End },
                new FfiEngineEvent { EventId = EngineEventId.AppSuspended, Phase = (byte)EngineEventPhase.End },
                new FfiEngineEvent { EventId = EngineEventId.AppResumed, Phase = (byte)EngineEventPhase.Start },
                new FfiEngineEvent { EventId = EngineEventId.AppLowMemory, Phase = (byte)EngineEventPhase.Start },
                new FfiEngineEvent { EventId = EngineEventId.AppQuit, Phase = (byte)EngineEventPhase.End },
            ],
            ReadOnlySpan<byte>.Empty
        );

        Swap();

        var focusEvents = Read<ApplicationFocusEvent>();
        Assert.Equal(2, focusEvents.Count);
        Assert.True(focusEvents[0].Focused);
        Assert.False(focusEvents[1].Focused);
        var suspendEvents = Read<ApplicationSuspendEvent>();
        Assert.Equal(2, suspendEvents.Count);
        Assert.True(suspendEvents[0].Suspended);
        Assert.False(suspendEvents[1].Suspended);
        Assert.Equal(1, Read<ApplicationLowMemoryEvent>().Count);
        Assert.Equal(1, Read<ApplicationQuitEvent>().Count);
    }

    [Fact]
    public void JointBreakEvents_Dispatch_Through_EngineEventDispatcher()
    {
        EngineEventDispatcher.DispatchBatch(
            [
                new FfiEngineEvent
                {
                    EventId = EngineEventId.Physics2DJointBroken,
                    Phase = (byte)EngineEventPhase.End,
                    F320 = 12.5f,
                    F321 = 3.25f,
                },
                new FfiEngineEvent
                {
                    EventId = EngineEventId.Physics3DJointBroken,
                    Phase = (byte)EngineEventPhase.End,
                    F320 = 99.5f,
                    F321 = 17.5f,
                },
            ],
            ReadOnlySpan<byte>.Empty
        );

        Swap();

        var breaks2D = Read<JointBrokenEvent2D>();
        Assert.Equal(1, breaks2D.Count);
        Assert.Equal(12.5f, breaks2D[0].BreakingForce);
        Assert.Equal(3.25f, breaks2D[0].BreakingTorque);

        var breaks3D = Read<JointBrokenEvent3D>();
        Assert.Equal(1, breaks3D.Count);
        Assert.Equal(99.5f, breaks3D[0].BreakingForce);
        Assert.Equal(17.5f, breaks3D[0].BreakingTorque);
    }

    [Fact]
    public void AnimationAndTimelineEvents_Dispatch_Enter_Exit_And_Payloads()
    {
        var clipId = new AssetId(Guid.Parse("11223344-5566-7788-99aa-bbccddeeff00"));
        var timelineId = new AssetId(Guid.Parse("00112233-4455-6677-8899-aabbccddeeff"));
        var refAsset = new AssetId(Guid.Parse("abcdef01-2345-6789-abcd-ef0123456789"));

        var arena = new List<byte>();

        uint tagEnterOffset = (uint)arena.Count;
        AppendUtf8String(arena, "HitBox");
        AppendU32(arena, 6);
        AppendTagEntryHeader(arena, "damage", 0);
        AppendF32(arena, 25.5f);
        AppendTagEntryHeader(arena, "combo", 1);
        AppendI32(arena, -3);
        AppendTagEntryHeader(arena, "crit", 2);
        arena.Add(1);
        AppendTagEntryHeader(arena, "label", 3);
        AppendUtf8String(arena, "heavy");
        AppendTagEntryHeader(arena, "dir", 4);
        AppendF32(arena, 1f);
        AppendF32(arena, 2f);
        AppendF32(arena, 3f);
        AppendTagEntryHeader(arena, "fx", 5);
        AppendAssetGuid(arena, refAsset);
        uint tagEnterLen = (uint)arena.Count - tagEnterOffset;

        uint tagExitOffset = (uint)arena.Count;
        AppendUtf8String(arena, "HitBox");
        AppendU32(arena, 0);
        uint tagExitLen = (uint)arena.Count - tagExitOffset;

        uint anim2dOffset = (uint)arena.Count;
        AppendAssetGuid(arena, clipId);
        uint anim2dLen = (uint)arena.Count - anim2dOffset;

        uint markerOffset = (uint)arena.Count;
        AppendUtf8String(arena, "cue-a");
        AppendU32(arena, 7);
        arena.Add(1);
        AppendUtf8String(arena, "track-1");
        AppendU32(arena, 1);
        AppendUtf8String(arena, "phase");
        AppendUtf8String(arena, "peak");
        uint markerLen = (uint)arena.Count - markerOffset;

        uint timelineOffset = (uint)arena.Count;
        AppendAssetGuid(arena, timelineId);
        uint timelineLen = (uint)arena.Count - timelineOffset;

        EngineEventDispatcher.DispatchBatch(
            [
                new FfiEngineEvent
                {
                    EventId = EngineEventId.AnimationTag,
                    Phase = (byte)EngineEventPhase.Start,
                    PayloadOffset = tagEnterOffset,
                    PayloadLen = tagEnterLen,
                },
                new FfiEngineEvent
                {
                    EventId = EngineEventId.AnimationTag,
                    Phase = (byte)EngineEventPhase.End,
                    PayloadOffset = tagExitOffset,
                    PayloadLen = tagExitLen,
                },
                new FfiEngineEvent
                {
                    EventId = EngineEventId.SpriteAnimatorFinished,
                    Phase = (byte)EngineEventPhase.End,
                    PayloadOffset = anim2dOffset,
                    PayloadLen = anim2dLen,
                },
                new FfiEngineEvent
                {
                    EventId = EngineEventId.TimelineMarker,
                    Phase = (byte)EngineEventPhase.End,
                    PayloadOffset = markerOffset,
                    PayloadLen = markerLen,
                },
                new FfiEngineEvent
                {
                    EventId = EngineEventId.TimelineFinished,
                    Phase = (byte)EngineEventPhase.End,
                    PayloadOffset = timelineOffset,
                    PayloadLen = timelineLen,
                },
            ],
            arena.ToArray()
        );

        Swap();

        var tags = Read<Animation.AnimationTagEvent>();
        Assert.Equal(2, tags.Count);
        Assert.Equal("HitBox", tags[0].TagName);
        Assert.Equal(Animation.TagEventType.Enter, tags[0].EventType);
        Assert.Equal(25.5f, Assert.IsType<Animation.TagPayloadValue.Float>(tags[0].Payload["damage"]).Value);
        Assert.Equal(-3, Assert.IsType<Animation.TagPayloadValue.Int>(tags[0].Payload["combo"]).Value);
        Assert.True(Assert.IsType<Animation.TagPayloadValue.Bool>(tags[0].Payload["crit"]).Value);
        Assert.Equal("heavy", Assert.IsType<Animation.TagPayloadValue.String>(tags[0].Payload["label"]).Value);
        var vec = Assert.IsType<Animation.TagPayloadValue.Vector3>(tags[0].Payload["dir"]).Value;
        Assert.Equal(new System.Numerics.Vector3(1f, 2f, 3f), vec);
        Assert.Equal(refAsset, Assert.IsType<Animation.TagPayloadValue.AssetRef>(tags[0].Payload["fx"]).Value);
        Assert.Equal(Animation.TagEventType.Exit, tags[1].EventType);
        Assert.Empty(tags[1].Payload);

        var anim2d = Read<Animation2D.SpriteAnimatorFinishedEvent>();
        Assert.Equal(1, anim2d.Count);
        Assert.Equal(clipId, anim2d[0].Clip.Id);

        var markers = Read<Timeline.TimelineMarkerEvent>();
        Assert.Equal(1, markers.Count);
        Assert.Equal(new Timeline.TimelineMarkerId("cue-a"), markers[0].Id);
        Assert.Equal(new Timeline.MarkerTypeId(7), markers[0].TypeId);
        Assert.Equal(new Timeline.TimelineBindingId("track-1"), markers[0].BindingId);
        Assert.Equal("peak", markers[0].Payload["phase"]);

        var finished = Read<Timeline.TimelineFinishedEvent>();
        Assert.Equal(1, finished.Count);
        Assert.Equal(timelineId, finished[0].Timeline.Id);
    }

    private static void AppendU32(List<byte> dst, uint value)
    {
        Span<byte> buf = stackalloc byte[4];
        System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(buf, value);
        dst.AddRange(buf);
    }

    private static void AppendI32(List<byte> dst, int value)
    {
        Span<byte> buf = stackalloc byte[4];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(buf, value);
        dst.AddRange(buf);
    }

    private static void AppendF32(List<byte> dst, float value)
    {
        Span<byte> buf = stackalloc byte[4];
        System.Buffers.Binary.BinaryPrimitives.WriteSingleLittleEndian(buf, value);
        dst.AddRange(buf);
    }

    private static void AppendUtf8String(List<byte> dst, string value)
    {
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(value);
        AppendU32(dst, (uint)bytes.Length);
        dst.AddRange(bytes);
    }

    private static void AppendTagEntryHeader(List<byte> dst, string key, byte kind)
    {
        AppendUtf8String(dst, key);
        dst.Add(kind);
    }

    private static void AppendAssetGuid(List<byte> dst, AssetId assetId)
    {
        Span<byte> bytes = stackalloc byte[16];
        Assert.True(assetId.Value.TryWriteBytes(bytes, bigEndian: true, out _));
        dst.AddRange(bytes);
    }
}
