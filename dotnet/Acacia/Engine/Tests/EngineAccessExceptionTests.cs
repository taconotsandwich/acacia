using System.Buffers.Binary;
using Acacia.Engine.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Coverage for the dedicated engine-access exception, the release-retained
/// script-thread check, and <see cref="ScriptBridge.Guard"/>'s fatal-channel
/// classification. The native fatal round-trip is exercised by the Rust FFI tests
/// (<c>crates/acacia-scripting-ffi/src/ffi/script/fatal.rs</c>); these pin the
/// managed side without a live native runtime by routing reports through
/// <see cref="EngineAccessFatal.TestSink"/> and by relying on the thread check
/// running before any FFI call.
/// </summary>
public class EngineAccessExceptionTests
{
    [Fact]
    public void Exception_CarriesActionableContext()
    {
        var ex = EngineAccessException.OffThread(
            typeof(EngineAccessProbeScript),
            entityBits: 0x2_0000_0007,
            scriptTypeId: 0xabcd
        );

        Assert.Equal(EngineAccessViolation.OffThread, ex.Violation);
        Assert.Equal(0x2_0000_0007ul, ex.EntityBits);
        Assert.Equal(typeof(EngineAccessProbeScript).FullName, ex.ScriptTypeName);
        Assert.Contains("script thread", ex.Message);
    }

    [Fact]
    public void ScriptThread_FreshThread_IsNotMarked_ThenMarkable()
    {
        bool markedBefore = true;
        bool markedAfter = false;

        // Run on a fresh thread that the engine never marked, isolated from
        // whatever marked state this test thread carries.
        var worker = new Thread(() =>
        {
            markedBefore = ScriptThread.IsCurrent;
            ScriptThread.MarkCurrent();
            markedAfter = ScriptThread.IsCurrent;
        });
        worker.Start();
        worker.Join();

        Assert.False(markedBefore, "a thread the engine never marked is not a script thread");
        Assert.True(markedAfter, "MarkCurrent makes the calling thread a script thread");
    }

    [Fact]
    public void Guard_MarksCallingThreadAsScriptThread()
    {
        bool markedInsideBody = false;
        ScriptBridge.Guard("probe", 0, () => markedInsideBody = ScriptThread.IsCurrent);

        Assert.True(markedInsideBody, "Guard must mark the dispatch thread before running the callback");
    }

    [Fact]
    public void Guard_EngineAccessException_RoutedToFatalChannel_NotSwallowed()
    {
        var thrown = EngineAccessException.OffThread(typeof(EngineAccessProbeScript), entityBits: 5, scriptTypeId: 7);
        EngineAccessException? reported = null;
        var originalError = Console.Error;
        var errorText = new StringWriter();

        EngineAccessFatal.TestSink = ex => reported = ex;
        Console.SetError(errorText);
        try
        {
            ScriptBridge.Guard("probe", 0, () => throw thrown);
        }
        finally
        {
            Console.SetError(originalError);
            EngineAccessFatal.TestSink = null;
        }

        Assert.Same(thrown, reported);
        Assert.DoesNotContain("threw and was contained", errorText.ToString());
    }

    [Fact]
    public void Guard_OrdinaryException_Swallowed_NotRoutedToFatalChannel()
    {
        bool fatalReported = false;
        var originalError = Console.Error;
        var errorText = new StringWriter();

        EngineAccessFatal.TestSink = _ => fatalReported = true;
        Console.SetError(errorText);
        try
        {
            ScriptBridge.Guard("probe", 0x1234, () => throw new InvalidOperationException("ordinary failure"));
        }
        finally
        {
            Console.SetError(originalError);
            EngineAccessFatal.TestSink = null;
        }

        Assert.False(fatalReported, "an ordinary exception must not reach the fatal channel");
        Assert.Contains("threw and was contained", errorText.ToString());
    }

    [Fact]
    public void PacketGuard_ReturnsOnlyFatalExceptions()
    {
        var originalError = Console.Error;
        var errorText = new StringWriter();

        Console.SetError(errorText);
        try
        {
            Assert.Null(ScriptBridge.GuardForDispatchPacket("probe", 0, () => { }));
            Assert.Null(
                ScriptBridge.GuardForDispatchPacket("probe", 0, () =>
                    throw new InvalidOperationException("ordinary failure")
                )
            );
            EngineAccessException fatal = Assert.IsType<EngineAccessException>(
                ScriptBridge.GuardForDispatchPacket("probe", 0, () =>
                    throw EngineAccessException.OffThread(
                        typeof(EngineAccessProbeScript),
                        entityBits: 1,
                        scriptTypeId: 2
                    )
                )
            );
            Assert.Equal(EngineAccessViolation.OffThread, fatal.Violation);
            Assert.Null(
                ScriptBridge.GuardForDispatchPacket("probe", 0, () =>
                    throw new ScriptPacketException(ScriptPacketStatus.NotFound, fatal: false, "ordinary packet miss")
                )
            );
            Assert.IsType<ScriptPacketException>(
                ScriptBridge.GuardForDispatchPacket("probe", 0, () =>
                    throw new ScriptPacketException(
                        ScriptPacketStatus.Internal,
                        fatal: true,
                        "fatal packet integrity failure"
                    )
                )
            );
            Assert.IsType<ScriptDispatchFatalException>(
                ScriptBridge.GuardForDispatchPacket("probe", 0, () =>
                    throw new ScriptDispatchFatalException("poisoned cache")
                )
            );

            TransformFrameCache.EndFailureForTests = new ScriptDispatchFatalException("fatal transform flush");
            Assert.IsType<ScriptDispatchFatalException>(ScriptBridge.GuardForDispatchPacket("probe", 0, () => { }));

            var bodyFatal = new ScriptDispatchFatalException("first fatal");
            TransformFrameCache.EndFailureForTests = new ScriptDispatchFatalException("second fatal");
            Assert.Same(bodyFatal, ScriptBridge.GuardForDispatchPacket("probe", 0, () => throw bodyFatal));

            TransformFrameCache.EndFailureForTests = new InvalidOperationException("ordinary flush failure");
            Assert.Null(ScriptBridge.GuardForDispatchPacket("probe", 0, () => { }));
        }
        finally
        {
            TransformFrameCache.EndFailureForTests = null;
            Console.SetError(originalError);
        }
    }

    [Fact]
    public void DispatchPhaseEntry_WireLayoutMatchesNativeContract()
    {
        var bytes = new byte[ScriptPacketWire.DispatchPhaseEntrySize];
        ScriptPacketWire.WriteDispatchPhaseEntry(
            bytes,
            new ScriptDispatchPhaseEntry(
                0x0102_0304_0506_0708,
                0x1112_1314_1516_1718,
                0x2122_2324_2526_2728,
                ScriptDispatchEntryFlags.Start | ScriptDispatchEntryFlags.Invoke,
                new ScriptFixedBlob(2, 3, 0x38, 0x39)
            )
        );

        Assert.Equal(40, bytes.Length);
        Assert.Equal(0x0102_0304_0506_0708UL, BinaryPrimitives.ReadUInt64LittleEndian(bytes));
        Assert.Equal(0x1112_1314_1516_1718UL, BinaryPrimitives.ReadUInt64LittleEndian(bytes.AsSpan(8)));
        Assert.Equal(0x2122_2324_2526_2728UL, BinaryPrimitives.ReadUInt64LittleEndian(bytes.AsSpan(16)));
        Assert.Equal(3U, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(24)));
        Assert.Equal(0x38U, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(28)));
        Assert.Equal(2, BinaryPrimitives.ReadUInt16LittleEndian(bytes.AsSpan(32)));
        Assert.Equal(3, BinaryPrimitives.ReadUInt16LittleEndian(bytes.AsSpan(34)));
        Assert.Equal(0x39U, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(36)));
    }

    [Fact]
    public void DispatchAttachmentEntry_WireLayoutMatchesNativeContract()
    {
        var bytes = new byte[ScriptPacketWire.DispatchAttachmentEntrySize];
        var entry = new ScriptDispatchAttachmentEntry(
            0x0102_0304_0506_0708,
            0x1112_1314_1516_1718,
            0x2122_2324_2526_2728,
            0x3132_3334_3536_3738,
            1,
            new ScriptFixedBlob(2, 3, 0x3C, 0x3D)
        );
        ScriptPacketWire.WriteDispatchAttachmentEntry(bytes, entry);

        Assert.Equal(48, bytes.Length);
        Assert.Equal(entry, ScriptPacketWire.ReadDispatchAttachmentEntry(bytes));
        Assert.Equal(1, bytes[32]);
        Assert.Equal(0, bytes[33]);
        Assert.Equal(0, bytes[34]);
        Assert.Equal(0, bytes[35]);
        Assert.Equal(0x3CU, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(36)));
        Assert.Equal(2, BinaryPrimitives.ReadUInt16LittleEndian(bytes.AsSpan(40)));
        Assert.Equal(3, BinaryPrimitives.ReadUInt16LittleEndian(bytes.AsSpan(42)));
        Assert.Equal(0x3DU, BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(44)));
    }

    [Fact]
    public void DispatchPhaseEntry_RejectsNonCanonicalOrOutOfBoundsFixedBlob()
    {
        var bytes = new byte[ScriptPacketWire.DispatchPhaseEntrySize];
        Assert.Throws<InvalidDataException>(() =>
            ScriptPacketWire.WriteDispatchPhaseEntry(
                bytes,
                new ScriptDispatchPhaseEntry(1, 2, 3, ScriptDispatchEntryFlags.Invoke, new ScriptFixedBlob(0, 1, 0, 0))
            )
        );
        Assert.Throws<InvalidDataException>(() =>
            ScriptPacketWire.WriteDispatchPhaseEntry(
                bytes,
                new ScriptDispatchPhaseEntry(
                    1,
                    2,
                    3,
                    ScriptDispatchEntryFlags.Invoke,
                    new ScriptFixedBlob(ScriptPacketWire.FixedArenaMaxPages, 0, 8, 1)
                )
            )
        );
        Assert.Throws<InvalidDataException>(() =>
            ScriptPacketWire.WriteDispatchPhaseEntry(
                bytes,
                new ScriptDispatchPhaseEntry(
                    1,
                    2,
                    3,
                    ScriptDispatchEntryFlags.Invoke,
                    new ScriptFixedBlob(0, 16_384, 8, 1)
                )
            )
        );
    }
}
