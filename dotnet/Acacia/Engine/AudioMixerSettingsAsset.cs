using Acacia.Engine.Serialization;

namespace Acacia.Engine;

/// <summary>Project-wide audio mixer configuration including sample rate, buffer size, and voice limits.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("audio_mixer")]
public class AudioMixerSettingsAsset : AcaciaDataAsset, ISerializationCallbacks
{
    /// <summary>Output sample rate in Hz.</summary>
    public int sample_rate = 48000;

    /// <summary>Audio buffer size in samples. Smaller values reduce latency but increase CPU load.</summary>
    public int buffer_size = 512;

    /// <summary>Maximum number of simultaneously audible voices sent to the audio device.</summary>
    public int physical_voices = 64;

    /// <summary>
    /// Maximum number of tracked voices, including those virtualized when exceeding physical voice count.
    /// </summary>
    public int virtual_voices = 512;

    public int command_queue_capacity = 4096;

    public int stream_ring_ms = 1500;

    public int stream_decode_frames = 1024;
    public int stream_read_chunk_bytes = 131072;
    public int stream_refill_percent = 50;
    public int stream_prebuffer_percent = 25;

    public int max_stream_voices = 16;

    /// <summary>The spatializer native code applies; managed code does not load it.</summary>
    [NonSerialized]
    public AudioSpatializer spatializer = AudioSpatializer.Panning;

    /// <summary>Speed of sound in meters per second for spatial calculations.</summary>
    public float speed_of_sound = 343.0f;

    public AudioSpeakerLayout? mix_layout;

    public string? output_device;

    public AudioBackend? output_backend;

    public AudioBackend? output_fallback_backend;

    public AudioOutputMode output_mode = AudioOutputMode.Realtime;

    public AudioMasterConfig master = new();
    public AudioBusConfig[] buses =
    [
        new() { name = "Music" },
        new() { name = "SFX" },
        new() { name = "Voice" },
        new() { name = "UI" },
    ];
    public AudioRetiredBusConfig[] retired_buses = [];
    public AudioSendConfig[] sends = [];
    public AudioVcaConfig[] vcas = [];

    /// <summary>A blank output device selects the default device, as it does natively.</summary>
    void ISerializationCallbacks.OnAfterLoad()
    {
        if (string.IsNullOrWhiteSpace(output_device))
            output_device = null;
    }
}
