using System.Buffers;
using System.Buffers.Binary;
using System.Text;
using Acacia.Engine.CompilerServices;
using Xunit;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed partial class ScriptDispatchPacketTests : IDisposable
{
    private const int Capacity = ScriptPacketWire.HeaderSize + ScriptPacketWire.MaxUtf8Bytes;
    private const int CanonicalEntryOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchControlSize;
    private const ulong AttachmentEntityBits = 0x0000000100000001;

    public ScriptDispatchPacketTests()
    {
        ScriptOwnerCache.EvictAll();
        ScriptDispatchPacket.OverlayBeginForTests = static () => { };
        ScriptDispatchPacket.OverlayEndForTests = static () => { };
    }

    public void Dispose()
    {
        ScriptDispatchPacket.OverlayBeginForTests = null;
        ScriptDispatchPacket.OverlayEndForTests = null;
        ScriptOwnerCache.EvictAll();
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI
    [Fact]
    public void DispatchUIEventContinuesAfterAnExceptionAndReturnsTheOutcome()
    {
        int received = 0;
        UI.UIListener faultingListener = _ => throw new InvalidOperationException("listener fixture");
        UI.UIListener nextListener = evt =>
        {
            Assert.True(evt.Cancelable);
            Assert.False(evt.DefaultPrevented);
            Assert.Equal(UI.UIDispatchPhase.Target, evt.DispatchPhase);
            evt.PreventDefault();
            evt.StopImmediatePropagation();
            received++;
        };
        ulong faulting = MarshalHelper.AllocTarget(faultingListener);
        ulong next = MarshalHelper.AllocTarget(nextListener);
        try
        {
            byte[] packet = UIDispatchRequest(faulting, next);
            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));
            var response = ScriptPacketWire.ReadHeader(packet);
            Assert.Equal(4U, response.PayloadLength);
            Assert.Equal(7U, BinaryPrimitives.ReadUInt32LittleEndian(packet.AsSpan((int)response.PayloadOffset)));
            Assert.Equal(1, received);
            // A once delivery leaves the handle to the slot that owns it.
            Assert.Same(faultingListener, MarshalHelper.GetTarget(faulting));
            Assert.Same(nextListener, MarshalHelper.GetTarget(next));
        }
        finally
        {
            MarshalHelper.Free(faulting);
            MarshalHelper.Free(next);
        }
    }

    [Fact]
    public void DispatchUIEventSkipsAFreedHandleAndOneHoldingNoListener()
    {
        int received = 0;
        UI.UIListener freedListener = _ => received += 10;
        UI.UIListener liveListener = _ => received++;
        ulong freed = MarshalHelper.AllocTarget(freedListener);
        ulong other = MarshalHelper.AllocTarget(new object());
        ulong live = MarshalHelper.AllocTarget(liveListener);
        // Freed once the others hold their values, so neither reuses it.
        MarshalHelper.Free(freed);
        try
        {
            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(UIDispatchRequest(freed, other, live)));
            Assert.Equal(1, received);
        }
        finally
        {
            MarshalHelper.Free(other);
            MarshalHelper.Free(live);
        }
    }

    [Fact]
    public void DispatchUIEventRejectsTheNullHandle()
    {
        Assert.Equal((uint)ScriptPacketStatus.InvalidPacket, Invoke(UIDispatchRequest(0)));
    }

    [Fact]
    public void ReleasingAListenersHandleLetsItsCollectibleContextUnload()
    {
        (WeakReference context, ulong handle) = HoldListenerFromUnloadingContext();
        try
        {
            CollectWhileAlive(context);
            Assert.True(context.IsAlive, "the handle a slot owns roots the listener's context");

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(GCHandleReleaseRequest(handle)));
            CollectWhileAlive(context);
            Assert.False(context.IsAlive);
        }
        finally
        {
            MarshalHelper.Free(handle);
        }
    }

    [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
    private static (WeakReference Context, ulong Handle) HoldListenerFromUnloadingContext()
    {
        var context = new System.Runtime.Loader.AssemblyLoadContext("UIListenerUnload", isCollectible: true);
        ulong handle = MarshalHelper.AllocTarget(CompileListenerDelegate(context, "UnloadingListener"));
        context.Unload();
        return (new WeakReference(context), handle);
    }

    private static void CollectWhileAlive(WeakReference reference)
    {
        for (int attempt = 0; attempt < 20 && reference.IsAlive; attempt++)
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
        }
    }

    [Fact]
    public void AddEventListenerRejectsNullBeforeContactingTheWorld()
    {
        var element = new UI.Element(default);
        Assert.Throws<ArgumentNullException>(() => element.AddEventListener("click", default, null!));
        Assert.Throws<ArgumentException>(() => element.AddEventListener("", default, static _ => { }));
    }

    [Fact]
    public void PassiveUIEventCannotCancelButCanStopPropagation()
    {
        byte[] encoded = UI.UIEventCodec.Write(new UI.UIEvent("click", bubbles: true, cancelable: true));
        var evt = UI.UIEventCodec.Read(encoded);
        evt.BeginDispatch(passive: true, outcome: 0);
        evt.PreventDefault();
        evt.StopPropagation();
        Assert.False(evt.DefaultPrevented);
        Assert.Equal(UI.UIEvent.Stopped, evt.Outcome);
    }

    private static UI.UIListener CompileListenerDelegate(
        System.Runtime.Loader.AssemblyLoadContext context,
        string typeName
    )
    {
        string source =
            $"using Acacia.Engine.UI; public static class {typeName} "
            + "{ public static void OnEvent(UIEvent e) { } }";
        var tree = Microsoft.CodeAnalysis.CSharp.CSharpSyntaxTree.ParseText(source);
        var references = new[]
        {
            Microsoft.CodeAnalysis.MetadataReference.CreateFromFile(typeof(object).Assembly.Location),
            Microsoft.CodeAnalysis.MetadataReference.CreateFromFile(typeof(UI.UIEvent).Assembly.Location),
        };
        var compilation = Microsoft.CodeAnalysis.CSharp.CSharpCompilation.Create(
            $"UIListenerTest_{typeName}",
            [tree],
            references,
            new Microsoft.CodeAnalysis.CSharp.CSharpCompilationOptions(
                Microsoft.CodeAnalysis.OutputKind.DynamicallyLinkedLibrary
            )
        );
        using var stream = new MemoryStream();
        var emit = compilation.Emit(stream);
        Assert.True(emit.Success, string.Join(System.Environment.NewLine, emit.Diagnostics));
        stream.Position = 0;
        var assembly = context.LoadFromStream(stream);
        var method = assembly.GetType(typeName, throwOnError: true)!.GetMethod("OnEvent")!;
        return method.CreateDelegate<UI.UIListener>();
    }

    private static byte[] UIDispatchRequest(params ulong[] listeners)
    {
        byte[] encodedEvent = UI.UIEventCodec.Write(new UI.UIEvent("click", bubbles: true, cancelable: true));
        int length = 8 + 16 * listeners.Length + encodedEvent.Length;
        int used = CanonicalEntryOffset + 8 + ScriptPacketWire.Align8(length);
        var packet = new byte[Math.Max(Capacity, used)];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchControl,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                (uint)used,
                0,
                1,
                ScriptPacketWire.HeaderSize,
                CanonicalEntryOffset,
                (uint)(used - CanonicalEntryOffset),
                1,
                0,
                1
            )
        );
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(ScriptPacketWire.HeaderSize),
            new ScriptDispatchControlRecord(ScriptDispatchControlKind.DispatchUIEvent, CanonicalEntryOffset, 1, 1, 0)
        );
        Span<byte> entry = packet.AsSpan(CanonicalEntryOffset);
        BinaryPrimitives.WriteUInt32LittleEndian(entry, (uint)length);
        BinaryPrimitives.WriteUInt32LittleEndian(entry[12..], (uint)listeners.Length);
        for (int i = 0; i < listeners.Length; i++)
        {
            Span<byte> call = entry[(16 + 16 * i)..];
            BinaryPrimitives.WriteUInt64LittleEndian(call, listeners[i]);
            BinaryPrimitives.WriteUInt32LittleEndian(call[12..], 1);
        }
        encodedEvent.CopyTo(entry[(16 + 16 * listeners.Length)..]);
        return packet;
    }
#endif

    [Fact]
    public void GCHandleReleaseFreesOnlyTheNamedHandles()
    {
        var releasedTarget = new object();
        var keptTarget = new object();
        ulong released = MarshalHelper.AllocTarget(releasedTarget);
        ulong kept = MarshalHelper.AllocTarget(keptTarget);
        try
        {
            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(GCHandleReleaseRequest(released)));
            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(GCHandleReleaseRequest(released)));

            Assert.Null(MarshalHelper.GetTarget(released));
            Assert.Same(keptTarget, MarshalHelper.GetTarget(kept));
        }
        finally
        {
            MarshalHelper.Free(released);
            MarshalHelper.Free(kept);
        }
    }

    [Fact]
    public void GCHandleReleaseRejectsTheNullHandleAndAContextEntity()
    {
        var target = new object();
        ulong held = MarshalHelper.AllocTarget(target);
        try
        {
            Assert.Equal((uint)ScriptPacketStatus.InvalidPacket, Invoke(GCHandleReleaseRequest(held, 0)));
            byte[] withContext = GCHandleReleaseRequest(held);
            BinaryPrimitives.WriteUInt64LittleEndian(
                withContext.AsSpan(ScriptPacketWire.HeaderSize + 24),
                AttachmentEntityBits
            );
            Assert.Equal((uint)ScriptPacketStatus.InvalidPacket, Invoke(withContext));

            Assert.Same(target, MarshalHelper.GetTarget(held));
        }
        finally
        {
            MarshalHelper.Free(held);
        }
    }

    private static byte[] GCHandleReleaseRequest(params ulong[] handles)
    {
        int used = CanonicalEntryOffset + 8 * handles.Length;
        var packet = new byte[Math.Max(Capacity, used)];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchControl,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                (uint)used,
                0,
                1,
                ScriptPacketWire.HeaderSize,
                CanonicalEntryOffset,
                (uint)(used - CanonicalEntryOffset),
                1,
                0,
                1
            )
        );
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(ScriptPacketWire.HeaderSize),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.ReleaseGCHandles,
                CanonicalEntryOffset,
                (uint)handles.Length,
                1,
                0
            )
        );
        for (int i = 0; i < handles.Length; i++)
            BinaryPrimitives.WriteUInt64LittleEndian(packet.AsSpan(CanonicalEntryOffset + 8 * i), handles[i]);
        return packet;
    }

    [Fact]
    public void EventDrainAllocatesTheSameAfterTheSharedPoolLosesItsArrays()
    {
        if (!NativeFfiFixture.IsAvailable("events.drain", "acacia_events_drain"))
            return;
        for (int frame = 0; frame < 8; frame++)
            EngineEventDispatcher.DrainAndDispatchAll();
        long steady = MeasureEventDrainAllocation();

        EmptySharedPool<FfiEngineEvent>();
        EmptySharedPool<byte>();

        Assert.Equal(steady, MeasureEventDrainAllocation());
    }

    /// <summary>
    /// Leaves the shared pool as a collection does when it finds memory short: with no array to
    /// hand out. An array rented and never returned is gone, and a rent that allocates took the last.
    /// </summary>
    internal static void EmptySharedPool<T>()
    {
        for (int length = 16; length <= 4096; length *= 2)
        {
            long before;
            do
            {
                before = GC.GetAllocatedBytesForCurrentThread();
                _ = ArrayPool<T>.Shared.Rent(length);
            } while (GC.GetAllocatedBytesForCurrentThread() == before);
        }
    }

    private static long MeasureEventDrainAllocation()
    {
        long before = GC.GetAllocatedBytesForCurrentThread();
        EngineEventDispatcher.DrainAndDispatchAll();
        return GC.GetAllocatedBytesForCurrentThread() - before;
    }

    [Fact]
    public void ApplicationSignalControlsReachTheirOwnCallback()
    {
        DispatchPacketApplicationSignalScript.Calls.Clear();
        ulong handle = MarshalHelper.Alloc(new DispatchPacketApplicationSignalScript());
        try
        {
            // One control per signal, exactly as the host emits them: each is a
            // separate callback, never one call carrying a flag.
            byte[] packet = BuildLifecycleControls(
                (ScriptDispatchControlKind.ApplicationFocusGained, [handle]),
                (ScriptDispatchControlKind.ApplicationFocusLost, [handle]),
                (ScriptDispatchControlKind.ApplicationSuspended, [handle]),
                (ScriptDispatchControlKind.ApplicationResumed, [handle]),
                (ScriptDispatchControlKind.LowMemory, [handle]),
                (ScriptDispatchControlKind.ApplicationQuit, [handle])
            );

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));
            Assert.Equal(
                new[] { "gained", "lost", "suspended", "resumed", "low memory", "quit" },
                DispatchPacketApplicationSignalScript.Calls
            );
        }
        finally
        {
            AcaciaScript.Current = null;
            MarshalHelper.Free(handle);
        }
    }

    [Fact]
    public void ControlKindPastTheLastKnownIsRejected()
    {
        byte[] packet = BuildLifecycleControls((ScriptDispatchControlKind.LowMemory, [0x1234UL]));
        // The writer refuses an undefined kind, so the record is patched after it.
        System.Buffers.Binary.BinaryPrimitives.WriteUInt16LittleEndian(
            packet.AsSpan(ScriptPacketWire.HeaderSize),
            (ushort)(ScriptDispatchControlKind.EndOfFrameWaits + 1)
        );

        AssertInvalidPacket(packet);
    }

    [Fact]
    public void AttachmentControlBindsCallbackFreeScriptOwner()
    {
        var script = new DispatchPacketAttachmentOnlyScript();
        script.SetManagedEnabled(false);
        ulong typeId = RegisterManagedType(script);
        const ulong attachmentIdentity = 0xa11;
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            Assert.Throws<InvalidOperationException>(() => script.PacketOwnerKey);
            byte[] packet = BuildAttachmentControls(handle, typeId, attachmentIdentity, includeLifecycle: false);

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));

            Assert.Equal(
                ScriptOwnerKey.ForScript(AttachmentEntityBits, typeId, script.ScriptLayoutId, attachmentIdentity),
                script.PacketOwnerKey
            );
        }
        finally
        {
            ScriptBridge.InvokeDestroy(handle, AttachmentEntityBits);
        }
    }

    [Fact]
    public void AttachmentControlPrecedesAwakeAndEnable()
    {
        DispatchPacketAttachmentLifecycleScript.AwakeOwner = null;
        DispatchPacketAttachmentLifecycleScript.EnableOwner = null;
        var script = new DispatchPacketAttachmentLifecycleScript();
        ulong typeId = RegisterManagedType(script);
        const ulong attachmentIdentity = 0xa12;
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            byte[] packet = BuildAttachmentControls(handle, typeId, attachmentIdentity, includeLifecycle: true);

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));

            ScriptOwnerKey expected = ScriptOwnerKey.ForScript(
                AttachmentEntityBits,
                typeId,
                script.ScriptLayoutId,
                attachmentIdentity
            );
            Assert.Equal(expected, DispatchPacketAttachmentLifecycleScript.AwakeOwner);
            Assert.Equal(expected, DispatchPacketAttachmentLifecycleScript.EnableOwner);
        }
        finally
        {
            ScriptBridge.InvokeDestroy(handle, AttachmentEntityBits);
        }
    }

    [Fact]
    public void AttachmentControlRejectsManagedTypeMismatchAsFatal()
    {
        var script = new DispatchPacketAttachmentOnlyScript();
        ulong typeId = RegisterManagedType(script);
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            byte[] packet = BuildAttachmentControls(handle, checked(typeId + 1), 0xa13, includeLifecycle: false);

            Assert.Equal((uint)ScriptPacketStatus.FatalManaged, Invoke(packet));
            Assert.Equal(ScriptPacketStatus.FatalManaged, ScriptPacketWire.ReadHeader(packet).Status);
            Assert.Throws<InvalidOperationException>(() => script.PacketOwnerKey);
        }
        finally
        {
            ScriptBridge.InvokeDestroy(handle, AttachmentEntityBits);
        }
    }

    [Fact]
    public void AttachmentControlRejectsZeroIdentityBeforeBinding()
    {
        var script = new DispatchPacketAttachmentOnlyScript();
        ulong typeId = RegisterManagedType(script);
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            byte[] packet = BuildAttachmentControls(handle, typeId, 0xa14, includeLifecycle: false);
            BinaryPrimitives.WriteUInt64LittleEndian(packet.AsSpan(CanonicalEntryOffset + 24), 0);

            Assert.Equal((uint)ScriptPacketStatus.InvalidPacket, Invoke(packet));
            Assert.Throws<InvalidOperationException>(() => script.PacketOwnerKey);
        }
        finally
        {
            MarshalHelper.Free(handle);
        }
    }

    [Fact]
    public unsafe void HeaderOnlyCapacityIsRejectedWithoutClaimingAResponsePacket()
    {
        var packet = new byte[ScriptPacketWire.HeaderSize];
        packet.AsSpan().Fill(0x5a);

        uint returned = Invoke(packet);

        Assert.Equal((uint)ScriptPacketStatus.InvalidPacket, returned);
        Assert.All(packet, value => Assert.Equal((byte)0x5a, value));
    }

    [Fact]
    public unsafe void MinimumResponseCapacityWritesCanonicalNonemptyErrorDetail()
    {
        var packet = new byte[ScriptPacketWire.HeaderSize + 1];

        Assert.Equal((uint)ScriptPacketStatus.InvalidPacket, Invoke(packet));

        ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);
        Assert.Equal(ScriptPacketStatus.InvalidPacket, response.Status);
        Assert.Equal((uint)ScriptPacketWire.HeaderSize, response.PayloadOffset);
        Assert.Equal(1U, response.PayloadLength);
        Assert.Equal((uint)packet.Length, response.UsedBytes);
        Assert.Equal(response.UsedBytes, response.RequiredBytes);
    }

    [Fact]
    public unsafe void ControlPacketAcceptsExactWholeNestedTail()
    {
        ulong handle = MarshalHelper.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            byte[] packet = BuildLifecycleControl(
                handle,
                CanonicalEntryOffset,
                CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
                CanonicalEntryOffset,
                ScriptPacketWire.DispatchLifecycleEntrySize
            );

            uint returned = Invoke(packet);
            ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);

            Assert.Equal((uint)ScriptPacketStatus.Ok, returned);
            Assert.Equal(ScriptPacketStatus.Ok, response.Status);
            Assert.Equal(ScriptPacketFlags.Response, response.Flags);
            Assert.Equal((uint)ScriptPacketWire.HeaderSize, response.UsedBytes);
            Assert.Equal(0U, response.PayloadOffset);
            Assert.Equal(0U, response.PayloadLength);
        }
        finally
        {
            MarshalHelper.Free(handle);
        }
    }

    [Fact]
    public unsafe void LifecycleControlTreatsWrongTypeHandleAsFatalManaged()
    {
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new object());
        try
        {
            byte[] packet = BuildLifecycleControl(
                HandleBits(handle),
                CanonicalEntryOffset,
                CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
                CanonicalEntryOffset,
                ScriptPacketWire.DispatchLifecycleEntrySize
            );

            uint returned = Invoke(packet);
            ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);

            Assert.Equal((uint)ScriptPacketStatus.FatalManaged, returned);
            Assert.Equal(ScriptPacketStatus.FatalManaged, response.Status);
            Assert.Equal(ScriptPacketFlags.Response | ScriptPacketFlags.Fatal, response.Flags);
            Assert.NotEqual(0U, response.PayloadLength);
        }
        finally
        {
            handle.Free();
        }
    }

    [Fact]
    public void EngineAccessExceptionReturnsFatalManagedResponse()
    {
        ulong handle = MarshalHelper.Alloc(new DispatchPacketFatalScript());
        try
        {
            byte[] packet = BuildLifecycleControl(
                handle,
                CanonicalEntryOffset,
                CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
                CanonicalEntryOffset,
                ScriptPacketWire.DispatchLifecycleEntrySize
            );

            uint returned = Invoke(packet);
            ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);
            string detail = new UTF8Encoding(false, true).GetString(
                packet,
                checked((int)response.PayloadOffset),
                checked((int)response.PayloadLength)
            );

            Assert.Equal((uint)ScriptPacketStatus.FatalManaged, returned);
            Assert.Equal(ScriptPacketStatus.FatalManaged, response.Status);
            Assert.Equal(ScriptPacketFlags.Response | ScriptPacketFlags.Fatal, response.Flags);
            Assert.Contains("script thread", detail);
        }
        finally
        {
            AcaciaScript.Current = null;
            MarshalHelper.Free(handle);
        }
    }

    [Fact]
    public void OrdinaryUserExceptionIsContainedAsOk()
    {
        ulong handle = MarshalHelper.Alloc(new DispatchPacketOrdinaryScript());
        try
        {
            byte[] packet = BuildLifecycleControl(
                handle,
                CanonicalEntryOffset,
                CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
                CanonicalEntryOffset,
                ScriptPacketWire.DispatchLifecycleEntrySize
            );

            uint returned = Invoke(packet);
            ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);

            Assert.Equal((uint)ScriptPacketStatus.Ok, returned);
            Assert.Equal(ScriptPacketStatus.Ok, response.Status);
            Assert.Equal(ScriptPacketFlags.Response, response.Flags);
            Assert.Equal((uint)ScriptPacketWire.HeaderSize, response.UsedBytes);
        }
        finally
        {
            AcaciaScript.Current = null;
            MarshalHelper.Free(handle);
        }
    }
}
