using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>A minimal concrete script; the base ctor is pure managed. Top-level
/// as the script source generator requires.</summary>
internal sealed partial class EngineAccessProbeScript : AcaciaScript
{
}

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
        var ex = EngineAccessException.OffThread(typeof(EngineAccessProbeScript), entityBits: 0x2_0000_0007, scriptTypeId: 0xabcd);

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
    public void RefreshScriptFieldBlob_OffThread_ThrowsOffThreadBeforeAnyFfi()
    {
        var script = new EngineAccessProbeScript();
        Exception? captured = null;

        // A fresh thread is never marked as the script thread, so the thread check
        // at the top of RefreshScriptFieldBlob throws before touching the FFI.
        var worker = new Thread(() =>
        {
            try
            {
                script.RefreshScriptFieldBlob();
            }
            catch (Exception ex)
            {
                captured = ex;
            }
        });
        worker.Start();
        worker.Join();

        var access = Assert.IsType<EngineAccessException>(captured);
        Assert.Equal(EngineAccessViolation.OffThread, access.Violation);
    }

    [Fact]
    public void ViolationForStatus_MapsBlobFailureStatus()
    {
        // StatusCode is internal, so the mapping is asserted in the method body
        // rather than via public [Theory] data.
        Assert.Equal(EngineAccessViolation.DeadEntity,
            EngineAccessException.ViolationForStatus(StatusCode.EntityDead));
        Assert.Equal(EngineAccessViolation.DetachedScript,
            EngineAccessException.ViolationForStatus(StatusCode.ScriptNotFound));
        Assert.Equal(EngineAccessViolation.DetachedScript,
            EngineAccessException.ViolationForStatus(StatusCode.ComponentNotFound));
        Assert.Equal(EngineAccessViolation.NoActiveWorld,
            EngineAccessException.ViolationForStatus(StatusCode.InternalError));
        Assert.Equal(EngineAccessViolation.DetachedScript,
            EngineAccessException.ViolationForStatus(StatusCode.InvalidArgument));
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

    /// <summary>
    /// The batched dispatch loop (<see cref="ScriptBridge.InvokeDispatchBatch"/>)
    /// keys its stop-or-continue decision on <see cref="ScriptBridge.GuardWithFatalSignal"/>:
    /// an ordinary script exception is contained and the loop continues with the
    /// next script (sibling isolation), while an engine-access exception signals
    /// fatal and the loop dispatches no further callbacks in that crossing.
    /// </summary>
    [Fact]
    public void GuardWithFatalSignal_SignalsFatalOnlyForEngineAccessException()
    {
        var originalError = Console.Error;
        var errorText = new StringWriter();

        EngineAccessFatal.TestSink = _ => { };
        Console.SetError(errorText);
        try
        {
            Assert.False(
                ScriptBridge.GuardWithFatalSignal("probe", 0, () => { }),
                "a clean callback must not signal fatal");
            Assert.False(
                ScriptBridge.GuardWithFatalSignal("probe", 0,
                    () => throw new InvalidOperationException("ordinary failure")),
                "an ordinary exception is contained, not fatal: the batch loop continues with the next script");
            Assert.True(
                ScriptBridge.GuardWithFatalSignal("probe", 0,
                    () => throw EngineAccessException.OffThread(
                        typeof(EngineAccessProbeScript), entityBits: 1, scriptTypeId: 2)),
                "an engine-access exception must signal the batch loop to stop dispatching");
        }
        finally
        {
            Console.SetError(originalError);
            EngineAccessFatal.TestSink = null;
        }
    }

    /// <summary>
    /// Pins the managed mirror of the native <c>ScriptBatchEntry</c>
    /// (<c>#[repr(C)]</c>, offsets 0/8/16/24/28, 32 bytes on 64-bit): the
    /// batched crossing reinterprets the native array in place, so any drift
    /// here silently corrupts every per-script dispatch.
    /// </summary>
    [Fact]
    public void ScriptBatchEntry_LayoutMatchesNativeContract()
    {
        Assert.Equal(32, Marshal.SizeOf<ScriptBridge.ScriptBatchEntry>());
        Assert.Equal((nint)0, Marshal.OffsetOf<ScriptBridge.ScriptBatchEntry>("GcHandle"));
        Assert.Equal((nint)8, Marshal.OffsetOf<ScriptBridge.ScriptBatchEntry>("EntityBits"));
        Assert.Equal((nint)16, Marshal.OffsetOf<ScriptBridge.ScriptBatchEntry>("BlobPtr"));
        Assert.Equal((nint)24, Marshal.OffsetOf<ScriptBridge.ScriptBatchEntry>("BlobSize"));
        Assert.Equal((nint)28, Marshal.OffsetOf<ScriptBridge.ScriptBatchEntry>("Flags"));
    }
}
