namespace Acacia.Engine;

public static partial class Audio
{
    /// <summary>True after the browser output clock advances; updated every 100 ms on the web.</summary>
    public static bool WebAutoplayResumed => AudioInterop.ReadBool(
        NativeMethods.acacia_audio_get_web_autoplay_resumed(), "Audio activation status failed");

    public static unsafe AudioDiagnostics Diagnostics
    {
        get
        {
            FfiAudioDiagnostics value;
            AudioInterop.Check(NativeMethods.acacia_audio_get_diagnostics((IntPtr)(&value)), "Audio diagnostics read failed");
            return new AudioDiagnostics(value.VoicesRejected, value.ScheduledRejected,
                value.CommandsDropped, value.CallbackDeadlineMisses,
                value.RenderAvgMicros, value.RenderMaxMicros,
                value.OutputStarvations, value.OutputUnderrunFrames, value.StreamStarvations,
                value.StreamUnderrunFrames, value.ReclaimOverflow,
                value.RenderAvgPercent, value.RenderMaxPercent,
                value.StreamAvgMicros, value.StreamMaxMicros,
                value.StreamProcessingAvgMicros,
                value.StreamProcessingMaxMicros,
                value.StreamIoAvgMicros,
                value.StreamIoMaxMicros,
                value.StreamIoCalls,
                value.StreamIoBytes);
        }
    }
}
