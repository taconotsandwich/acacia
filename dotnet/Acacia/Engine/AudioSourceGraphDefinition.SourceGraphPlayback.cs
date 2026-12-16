namespace Acacia.Engine;

public sealed partial class AudioSourceGraphDefinition
{
    /// <summary>
    /// Resolve assets and compile off the audio thread. Requires an audio output; an optional finished trigger begins
    /// the configured tail.
    /// </summary>
    public AudioSourceGraph Prepare(
        uint sampleRate,
        AudioSourceGraphOptions? options = null,
        IReadOnlyDictionary<string, AudioClipAsset>? clips = null
    )
    {
        using AudioMemory memory = AudioMemory.FromRuntime();
        return Prepare(memory, sampleRate, options, clips);
    }

    internal unsafe AudioSourceGraph Prepare(
        AudioMemory memory,
        uint sampleRate,
        AudioSourceGraphOptions? options = null,
        IReadOnlyDictionary<string, AudioClipAsset>? clips = null
    )
    {
        ArgumentNullException.ThrowIfNull(memory);
        ulong owner = memory.RequireHandle();
        ArgumentOutOfRangeException.ThrowIfZero(sampleRate);
        var limits = options ?? new AudioSourceGraphOptions();
        limits.Validate();
        byte[] bytes = ToRuntimeBytes();
        var layout = ValidateBytes(bytes, sampleRate, clips);
        using var scope = new AudioGraphClipScope(clips);
        ulong handle;
        fixed (byte* data = bytes)
        fixed (FfiAudioGraphClip* bindings = scope.Bindings)
            AudioInterop.Check(
                NativeMethods.acacia_audio_source_graph_prepare(
                    owner,
                    (IntPtr)data,
                    (uint)bytes.Length,
                    sampleRate,
                    limits.TailSeconds,
                    limits.ControlCapacity,
                    (IntPtr)bindings,
                    (uint)scope.Bindings.Length,
                    (IntPtr)(&handle)
                ),
                "Source graph preparation failed"
            );
        GC.KeepAlive(clips);
        GC.KeepAlive(memory);
        return new AudioSourceGraph(handle, sampleRate, limits, layout);
    }
}
