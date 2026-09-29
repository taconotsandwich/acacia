using System.Runtime.InteropServices;
using System.Text;
using PinnedHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

/// <summary>
/// Owns the native arguments of one play call: the options struct and the
/// spatializer name, voice preset, marker positions, concurrency options and
/// mix matrix passed beside it.
/// </summary>
internal sealed class AudioPlayScope : IDisposable
{
    private PinnedHandle spatializer;
    private PinnedHandle markers;
    private AudioPresetScope? preset;
    private AudioConcurrencyPins? concurrency;
    private AudioMixMatrixPins? mixMatrix;
    private AudioSchedule? schedule;
    internal FfiAudioPlayOptions Value { get; private set; }
    internal IntPtr SpatializerName { get; private set; }
    internal uint SpatializerLength { get; private set; }
    internal IntPtr Preset => preset?.Pointer ?? IntPtr.Zero;
    internal IntPtr MarkerPositions { get; private set; }
    internal uint MarkerCount { get; private set; }
    internal IntPtr Concurrency => concurrency?.Pointer ?? IntPtr.Zero;
    internal IntPtr MixMatrix => mixMatrix?.Pointer ?? IntPtr.Zero;

    internal AudioPlayScope(in AudioPlayOptions options)
    {
        try
        {
            AudioGuards.RequirePlayOptions(options, nameof(options));
            float[]? positions = options.MarkerPositions?.ToArray();
            AudioScheduledTime? at = options.StartAt;
            if (options.Quantize is { } grid && grid != Quantization.None)
            {
                schedule = AudioClock.ScheduleQuantized(grid, options.QuantizeBeatMultiple ?? 1);
                at = schedule.Time;
            }
            Value = FfiAudioPlayOptions.From(options with { StartAt = at, Quantize = null, QuantizeBeatMultiple = null });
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
            preset = new AudioPresetScope(options.Preset);
            concurrency = new AudioConcurrencyPins(options.Concurrency);
            mixMatrix = new AudioMixMatrixPins(options.MixMatrix);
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
        if (markers.IsAllocated) markers.Free();
        if (spatializer.IsAllocated) spatializer.Free();
        Value = default;
        SpatializerName = IntPtr.Zero;
        SpatializerLength = 0;
        MarkerPositions = IntPtr.Zero;
        MarkerCount = 0;
        AudioSchedule? retained = schedule;
        schedule = null;
        retained?.Dispose();
    }
}
