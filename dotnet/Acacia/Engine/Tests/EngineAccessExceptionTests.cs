using System;
using System.IO;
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
}
