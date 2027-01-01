using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine.Audio;
using PinnedHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

/// <summary>
/// Owns the native arguments of one play call: the options struct and the
/// spatializer name, voice preset, marker positions, concurrency options,
/// mix matrix, ambisonic options and attenuation curve passed beside it.
/// The play call reads the world pose of the node it plays at, so opening the
/// scope commits the pending transform writes.
/// </summary>
internal sealed class AudioPlayScope : IDisposable
{
    private PinnedHandle _spatializer;
    private PinnedHandle _markers;
    private PinnedHandle _attenuation;
    private AudioPresetScope? _preset;
    private AudioConcurrencyPins? _concurrency;
    private AudioMixMatrixPins? _mixMatrix;
    private AudioAmbisonicPins? _ambisonic;
    private AudioScheduledTime? _at;
    private MusicalTime? _schedule;
    internal FfiAudioPlayOptions Value { get; private set; }
    internal IntPtr SpatializerName { get; private set; }
    internal uint SpatializerLength { get; private set; }
    internal IntPtr Preset => _preset?.Pointer ?? IntPtr.Zero;
    internal IntPtr MarkerPositions { get; private set; }
    internal uint MarkerCount { get; private set; }
    internal IntPtr Concurrency => _concurrency?.Pointer ?? IntPtr.Zero;
    internal IntPtr MixMatrix => _mixMatrix?.Pointer ?? IntPtr.Zero;
    internal IntPtr Ambisonic => _ambisonic?.Pointer ?? IntPtr.Zero;
    internal IntPtr AttenuationCurve { get; private set; }
    internal uint AttenuationCurveCount { get; private set; }

    internal AudioPlayScope(in AudioPlayOptions options)
    {
        try
        {
            AudioGuards.RequirePlayOptions(options, nameof(options));
            AudioGuards.RequireParameter(
                options.Ambisonic is null || (options.MixMatrix is null && options.Spatializer is null),
                "channel layout",
                "ambisonic playback owns channel decoding and cannot use a point spatializer or a custom mix matrix"
            );
            float[] positions = [.. options.MarkerPositions];
            AudioScheduledTime? at = options.StartAt;
            if (options.Quantize is { } grid && grid != Quantization.Immediate)
            {
                at = AudioClock.ScheduleQuantized(grid);
                _schedule = ((AudioScheduledTime.Musical)at).Time;
            }
            _at = at;
            Value = FfiAudioPlayOptions.From(
                options with
                {
                    StartAt = at,
                    Quantize = null,
                }
            );
            if (options.Spatializer is { } renderer)
            {
                byte[] name = Encoding.UTF8.GetBytes(renderer.Name);
                _spatializer = PinnedHandle.Alloc(name, GCHandleType.Pinned);
                SpatializerName = _spatializer.AddrOfPinnedObject();
                SpatializerLength = (uint)name.Length;
            }
            if (positions.Length > 0)
            {
                _markers = PinnedHandle.Alloc(positions, GCHandleType.Pinned);
                MarkerPositions = _markers.AddrOfPinnedObject();
                MarkerCount = (uint)positions.Length;
            }
            if (options.Attenuation?.CopyCurve() is { Length: > 0 } points)
            {
                _attenuation = PinnedHandle.Alloc(points, GCHandleType.Pinned);
                AttenuationCurve = _attenuation.AddrOfPinnedObject();
                AttenuationCurveCount = (uint)points.Length;
            }
            _preset = new AudioPresetScope(options.Preset);
            _concurrency = new AudioConcurrencyPins(options.Concurrency == default ? null : options.Concurrency);
            _mixMatrix = new AudioMixMatrixPins(options.MixMatrix);
            _ambisonic = new AudioAmbisonicPins(options.Ambisonic);
            TransformFrameCache.CommitPendingWrites();
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    public void Dispose()
    {
        _preset?.Dispose();
        _preset = null;
        _concurrency?.Dispose();
        _concurrency = null;
        _mixMatrix?.Dispose();
        _mixMatrix = null;
        _ambisonic?.Dispose();
        _ambisonic = null;
        if (_attenuation.IsAllocated)
            _attenuation.Free();
        if (_markers.IsAllocated)
            _markers.Free();
        if (_spatializer.IsAllocated)
            _spatializer.Free();
        Value = default;
        SpatializerName = IntPtr.Zero;
        SpatializerLength = 0;
        MarkerPositions = IntPtr.Zero;
        MarkerCount = 0;
        AttenuationCurve = IntPtr.Zero;
        AttenuationCurveCount = 0;
        GC.KeepAlive(_at);
        _at = null;
        _schedule?.Dispose();
        _schedule = null;
    }
}
