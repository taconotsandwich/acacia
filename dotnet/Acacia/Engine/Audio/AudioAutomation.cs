namespace Acacia.Engine.Audio;

/// <summary>
/// An accepted DSP clock curve. Edits preserve identity; cancellation or a new schedule on the target invalidates it.
/// </summary>
public readonly record struct AudioAutomation
{
    internal const int MaxPoints = 4096;
    private readonly ulong _id;
    private readonly AudioAutomationTarget? _target;

    internal AudioAutomation(AudioAutomationTarget target, ulong id)
    {
        _target = target;
        _id = id;
    }

    public AudioAutomationTarget Target =>
        _target ?? throw new InvalidOperationException("Audio automation handle is empty.");

    public override string ToString() => $"AudioAutomation {{ Target = {_target}, Id = {_id} }}";

    public unsafe void ReplacePoints(ReadOnlySpan<AudioAutomationPoint> points)
    {
        FfiAudioAutomationTarget target = Target.ToNative();
        FfiAudioAutomationPoint[] native = Target.Resolve(points);
        fixed (FfiAudioAutomationPoint* pointer = native)
            AudioInterop.Check(
                NativeMethods.acacia_audio_automation_replace((IntPtr)(&target), _id, (IntPtr)pointer, native.Length),
                "Automation replacement failed"
            );
    }

    public unsafe void AddPoint(AudioAutomationPoint point)
    {
        FfiAudioAutomationTarget target = Target.ToNative();
        FfiAudioAutomationPoint native = Target.Resolve(point);
        AudioInterop.Check(
            NativeMethods.acacia_audio_automation_add_point(
                (IntPtr)(&target),
                _id,
                native.DspSample,
                native.Value,
                native.Shape
            ),
            "Automation point change failed"
        );
    }

    public unsafe void RemovePoints(ulong first, ulong last)
    {
        FfiAudioAutomationTarget target = Target.ToNative();
        AudioGuards.RequireParameter(last >= first, "automation points", "automation range must be ordered");
        AudioInterop.Check(
            NativeMethods.acacia_audio_automation_remove_points((IntPtr)(&target), _id, first, last),
            "Automation point removal failed"
        );
    }

    /// <summary>Remove the curve and expose the current base control, including fades and snapshots.</summary>
    public unsafe void Cancel()
    {
        FfiAudioAutomationTarget target = Target.ToNative();
        AudioInterop.Check(
            NativeMethods.acacia_audio_automation_cancel((IntPtr)(&target), _id),
            "Automation cancellation failed"
        );
    }

    public unsafe AudioAutomationPoint[] Points
    {
        get
        {
            FfiAudioAutomationTarget target = Target.ToNative();
            int count = NativeMethods.acacia_audio_automation_get_points((IntPtr)(&target), _id, IntPtr.Zero, 0);
            for (int attempt = 0; attempt < 3; attempt++)
            {
                if (count < 0 || count > MaxPoints)
                    throw new InvalidOperationException("Automation point read failed");
                var native = new FfiAudioAutomationPoint[count];
                int actual;
                fixed (FfiAudioAutomationPoint* pointer = native)
                    actual = NativeMethods.acacia_audio_automation_get_points(
                        (IntPtr)(&target),
                        _id,
                        (IntPtr)pointer,
                        native.Length
                    );
                if (actual < 0 || actual > MaxPoints)
                    throw new InvalidOperationException("Automation point read failed");
                if (actual <= count)
                {
                    var points = new AudioAutomationPoint[actual];
                    for (int i = 0; i < actual; i++)
                        points[i] = new(native[i].DspSample, native[i].Value, (CurveShape)native[i].Shape);
                    return points;
                }
                count = actual;
            }
            throw new InvalidOperationException("Automation changed repeatedly during the read");
        }
    }
}
