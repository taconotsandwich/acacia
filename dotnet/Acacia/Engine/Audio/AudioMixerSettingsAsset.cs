using Acacia.Engine.Serialization;

namespace Acacia.Engine.Audio;

/// <summary>Project-wide audio mixer configuration including sample rate, buffer size, and voice limits.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("audio_mixer")]
[AssetCatalogType("acacia.audio.audiomixersettings")]
public sealed class AudioMixerSettingsAsset : AcaciaDataAsset, ISerializationCallbacks
{
    /// <summary>Output sample rate in Hz.</summary>
    public int SampleRate = 48000;

    /// <summary>Audio buffer size in samples. Smaller values reduce latency but increase CPU load.</summary>
    public int BufferSize = 512;

    /// <summary>Maximum number of simultaneously audible voices sent to the audio device.</summary>
    public int PhysicalVoices = 64;

    /// <summary>
    /// Maximum number of tracked voices, including those virtualized when exceeding physical voice count.
    /// </summary>
    public int VirtualVoices = 512;

    public int CommandQueueCapacity = 4096;

    public int StreamRingMs = 1500;

    public int StreamDecodeFrames = 1024;
    public int StreamReadChunkBytes = 131072;
    public int StreamRefillPercent = 50;
    public int StreamPrebufferPercent = 25;

    public int MaxStreamVoices = 16;

    /// <summary>The spatializer native code applies; managed code does not load it.</summary>
    [NonSerialized]
    public AudioSpatializer Spatializer = AudioSpatializer.Panning;

    /// <summary>Speed of sound in meters per second for spatial calculations.</summary>
    public float SpeedOfSound = 343.0f;

    public AudioSpeakerLayout? MixLayout;

    public string? OutputDevice;

    public AudioBackend? OutputBackend;

    public AudioBackend? OutputFallbackBackend;

    public AudioOutputMode OutputMode = AudioOutputMode.Realtime;

    public AudioMasterConfig Master = new();
    public AudioBusConfig[] Buses =
    [
        new() { Name = "Music" },
        new() { Name = "SFX" },
        new() { Name = "Voice" },
        new() { Name = "UI" },
    ];
    public AudioRetiredBusConfig[] RetiredBuses = [];
    public AudioSendConfig[] Sends = [];
    public AudioVcaConfig[] Vcas = [];

    /// <summary>A blank output device selects the default device, as it does natively.</summary>
    void ISerializationCallbacks.OnAfterLoad()
    {
        if (string.IsNullOrWhiteSpace(OutputDevice))
            OutputDevice = null;
    }
}
