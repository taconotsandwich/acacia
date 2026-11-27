using Acacia.Engine.Particles;
using static global::Acacia.Engine.Events;
using EventBus_TestEvent = global::Acacia.Engine.EventBus<Acacia.Engine.Tests.TestEvent>;
using EventBus_OtherEvent = global::Acacia.Engine.EventBus<Acacia.Engine.Tests.OtherEvent>;
using EventBus_ReferenceEvent = global::Acacia.Engine.EventBus<Acacia.Engine.Tests.ReferenceEvent>;
using Xunit;

namespace Acacia.Engine.Tests;

public struct TestEvent
{
    public int Value;
}

public struct OtherEvent
{
    public string Name;
}

public sealed class ReferenceEvent
{
    public string Name { get; init; } = string.Empty;
}

public sealed class TestEventHandler : AcaciaScript, IHandle<TestEvent>
{
    public int Count { get; private set; }
    public int LastValue { get; private set; }
    public bool SawCurrent { get; private set; }

    public void Handle(TestEvent e)
    {
        Count++;
        LastValue = e.Value;
        SawCurrent = ReferenceEquals(AcaciaScript.Current, this);
    }
}

public sealed class ThrowingEventHandler : AcaciaScript, IHandle<TestEvent>
{
    public void Handle(TestEvent e) => throw new InvalidOperationException(e.Value.ToString());
}

public sealed class ReferenceEventHandler : AcaciaScript, IHandle<ReferenceEvent>
{
    public int Count { get; private set; }

    public ReferenceEvent? LastEvent { get; private set; }

    public void Handle(ReferenceEvent e)
    {
        Count++;
        LastEvent = e;
    }
}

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
        Assert.Throws<ArgumentNullException>(
            () => Events.SendTo<TestEvent>((AcaciaScript)null!, new TestEvent { Value = 1 }));
        Assert.Throws<ArgumentNullException>(
            () => EventBus_TestEvent.SendTo((AcaciaScript)null!, new TestEvent { Value = 1 }));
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
            EventBus_TestEvent.SendTo(targetNode, new TestEvent { Value = 11 }));
    }

    [Fact]
    public void Read_Copies_To_Caller_Buffer()
    {
        Send(new TestEvent { Value = 1 });
        Send(new TestEvent { Value = 2 });
        Swap();

        Span<TestEvent> buffer = stackalloc TestEvent[1];
        int count = Read(buffer);

        Assert.Equal(1, count);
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
    public void ParticleDeathEvents_Dispatch_From_Native_Buffers()
    {
        Particles3D.ParticleEventDispatcher3D.DispatchNativeDeaths(stackalloc FfiParticleDeathEvent[]
        {
            new()
            {
                Emitter = new Entity { Bits = 0 },
                Position = new Vec3 { X = 1f, Y = 2f, Z = 3f },
                Velocity = new Vec3 { X = 4f, Y = 5f, Z = 6f },
                Lifetime = 0.25f,
                Dimension = 2,
            },
        });
        Particles2D.ParticleEventDispatcher2D.DispatchNativeDeaths(stackalloc FfiParticleDeathEvent[]
        {
            new()
            {
                Position = new Vec3 { X = 7f, Y = 8f },
                Velocity = new Vec3 { X = 9f, Y = 10f },
                Lifetime = 0.5f,
                Dimension = 1,
            },
        });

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
    public void ParticleCollisionEvents_Dispatch_From_Native_Buffers()
    {
        Particles3D.ParticleEventDispatcher3D.DispatchNativeCollisions(stackalloc FfiParticleCollisionEvent[]
        {
            new()
            {
                Position = new Vec3 { X = 1f, Y = 2f, Z = 3f },
                Normal = new Vec3 { X = 0f, Y = 1f, Z = 0f },
                CollidedEntity = new Entity { Bits = 0 },
                Dimension = 2,
            },
        });
        Particles2D.ParticleEventDispatcher2D.DispatchNativeCollisions(stackalloc FfiParticleCollisionEvent[]
        {
            new()
            {
                Position = new Vec3 { X = 4f, Y = 5f },
                Normal = new Vec3 { X = 1f, Y = 0f },
                Dimension = 1,
            },
        });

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
        Particles3D.ParticleEventDispatcher3D.DispatchNativeFinished(stackalloc FfiParticleSystemFinishedEvent[]
        {
            new() { Dimension = 2 },
        });
        Particles2D.ParticleEventDispatcher2D.DispatchNativeFinished(stackalloc FfiParticleSystemFinishedEvent[]
        {
            new() { Dimension = 1 },
            new() { Dimension = 1 },
        });

        Swap();

        Assert.Equal(1, Read<ParticleSystemFinishedEvent3D>().Count);
        Assert.Equal(2, Read<ParticleSystemFinishedEvent2D>().Count);
        Assert.Null(Read<ParticleSystemFinishedEvent2D>()[0].Emitter);
    }

    [Fact]
    public void ParticleEvents_Of_Another_Dimension_Are_Rejected()
    {
        Assert.Throws<InvalidOperationException>(() =>
            Particles2D.ParticleEventDispatcher2D.DispatchNativeFinished(stackalloc FfiParticleSystemFinishedEvent[]
            {
                new() { Dimension = 2 },
            }));
        Assert.Throws<InvalidOperationException>(() =>
            Particles3D.ParticleEventDispatcher3D.DispatchNativeFinished(stackalloc FfiParticleSystemFinishedEvent[]
            {
                new() { Dimension = 3 },
            }));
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
}
