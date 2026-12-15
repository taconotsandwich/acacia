using System.Runtime.InteropServices;
using System.Text;
using PinnedHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

/// <summary>
/// Owns the native arguments of one play call: the options struct and the
/// spatializer name, voice preset, marker positions, concurrency options,
/// mix matrix, ambisonic options and attenuation curve passed beside it.
/// </summary>
internal sealed class AudioPlayScope : IDisposable
{
    private PinnedHandle spatializer;
    private PinnedHandle markers;
    private PinnedHandle attenuation;
    private AudioPresetScope? preset;
    private AudioConcurrencyPins? concurrency;
    private AudioMixMatrixPins? mixMatrix;
    private AudioAmbisonicPins? ambisonic;
    private AudioSchedule? schedule;
    internal FfiAudioPlayOptions Value { get; private set; }
    internal IntPtr SpatializerName { get; private set; }
    internal uint SpatializerLength { get; private set; }
    internal IntPtr Preset => preset?.Pointer ?? IntPtr.Zero;
    internal IntPtr MarkerPositions { get; private set; }
    internal uint MarkerCount { get; private set; }
    internal IntPtr Concurrency => concurrency?.Pointer ?? IntPtr.Zero;
    internal IntPtr MixMatrix => mixMatrix?.Pointer ?? IntPtr.Zero;
    internal IntPtr Ambisonic => ambisonic?.Pointer ?? IntPtr.Zero;
    internal IntPtr AttenuationCurve { get; private set; }
    internal uint AttenuationCurveCount { get; private set; }

    internal AudioPlayScope(in AudioPlayOptions options)
    {
        try
        {
            AudioGuards.RequirePlayOptions(options, nameof(options));
            if (options.Ambisonic is not null && (options.MixMatrix is not null || options.Spatializer is not null))
                throw new ArgumentException(
                    "Ambisonic playback owns decoding and cannot use a custom matrix or point spatializer.",
                    nameof(options)
                );
            float[]? positions = options.MarkerPositions?.ToArray();
            AudioAttenuationPoint[]? curve = options.Attenuation?.Curve?.ToArray();
            AudioScheduledTime? at = options.StartAt;
            if (options.Quantize is { } grid && grid != Quantization.Immediate)
            {
                schedule = AudioClock.ScheduleQuantized(grid);
                at = schedule.Time;
            }
            Value = FfiAudioPlayOptions.From(
                options with
                {
                    StartAt = at,
                    Quantize = null,
                    Attenuation = options.Attenuation is { } falloff ? falloff with { Curve = curve } : null,
                }
            );
            if (options.Spatializer is { } renderer)
            {
                byte[] name = Encoding.UTF8.GetBytes(renderer.Name);
                spatializer = PinnedHandle.Alloc(name, GCHandleType.Pinned);
                SpatializerName = spatializer.AddrOfPinnedObject();
                SpatializerLength = (uint)name.Length;
            }
            if (positions is { Length: > 0 })
            {
                markers = PinnedHandle.Alloc(positions, GCHandleType.Pinned);
                MarkerPositions = markers.AddrOfPinnedObject();
                MarkerCount = (uint)positions.Length;
            }
            if (curve is { Length: > 0 })
            {
                FfiAudioAttenuationPoint[] points = curve
                    .Select(point => new FfiAudioAttenuationPoint { Distance = point.Distance, Gain = point.Gain })
                    .ToArray();
                attenuation = PinnedHandle.Alloc(points, GCHandleType.Pinned);
                AttenuationCurve = attenuation.AddrOfPinnedObject();
                AttenuationCurveCount = (uint)points.Length;
            }
            preset = new AudioPresetScope(options.Preset);
            concurrency = new AudioConcurrencyPins(options.Concurrency);
            mixMatrix = new AudioMixMatrixPins(options.MixMatrix);
            ambisonic = new AudioAmbisonicPins(options.Ambisonic);
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    public void Dispose()
    {
        preset?.Dispose();
        preset = null;
        concurrency?.Dispose();
        concurrency = null;
        mixMatrix?.Dispose();
        mixMatrix = null;
        ambisonic?.Dispose();
        ambisonic = null;
        if (attenuation.IsAllocated)
            attenuation.Free();
        if (markers.IsAllocated)
            markers.Free();
        if (spatializer.IsAllocated)
            spatializer.Free();
        Value = default;
        SpatializerName = IntPtr.Zero;
        SpatializerLength = 0;
        MarkerPositions = IntPtr.Zero;
        MarkerCount = 0;
        AttenuationCurve = IntPtr.Zero;
        AttenuationCurveCount = 0;
        AudioSchedule? retained = schedule;
        schedule = null;
        retained?.Dispose();
    }
}
