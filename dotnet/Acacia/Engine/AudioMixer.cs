namespace Acacia.Engine;

public enum AudioLatencyCompensationState : byte
{
    Disabled,
    Pending,
    Active,
    BudgetExceeded,
    FormatMismatch,
}

public readonly record struct AudioLatencyCompensationStatus(
    AudioLatencyCompensationState State, uint BudgetFrames, uint RequiredFrames);

/// <summary>Typed access to audio mixer buses.</summary>
public static partial class AudioMixer
{
    /// <summary>Reset all bus and bus-effect costs without changing signal meters or DSP state.</summary>
    public static void ResetCosts() => AudioInterop.Check(
        NativeMethods.acacia_audio_mixer_reset_costs(), "Audio mixer cost reset failed");
    /// <summary>Align audio routes to a fixed total DSP delay. Zero disables compensation.</summary>
    public static void SetLatencyCompensation(uint frames) =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_set_latency_compensation(frames),
            "Audio latency compensation setup failed");

    public static unsafe AudioLatencyCompensationStatus LatencyCompensation
    {
        get
        {
            FfiAudioLatencyCompensationStatus status;
            AudioInterop.Check(NativeMethods.acacia_audio_mixer_get_latency_compensation((IntPtr)(&status)),
                "Audio latency compensation query failed");
            return new((AudioLatencyCompensationState)status.State, status.BudgetFrames, status.RequiredFrames);
        }
    }

    /// <summary>The root master bus.</summary>
    public static AudioBus MasterBus => GetBus(AudioBusId.Master);

    /// <summary>The default music bus.</summary>
    public static AudioBus MusicBus => GetBus(AudioBusId.Music);

    /// <summary>The default sound-effects bus.</summary>
    public static AudioBus SfxBus => GetBus(AudioBusId.Sfx);

    /// <summary>The default voice/dialogue bus.</summary>
    public static AudioBus VoiceBus => GetBus(AudioBusId.Voice);

    /// <summary>The default user-interface bus.</summary>
    public static AudioBus UiBus => GetBus(AudioBusId.Ui);

    /// <summary>Return a typed handle for a generated bus identifier.</summary>
    public static AudioBus GetBus(AudioBusId id) => new(id);

    public static unsafe AudioBus GetBus(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(path, nameof(path));
        uint id;
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_mixer_find_bus((IntPtr)data, bytes.Length, (IntPtr)(&id)), "Audio bus lookup failed");
        return GetBus(new AudioBusId(id));
    }

    public static unsafe AudioVCA GetVCA(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        uint id;
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_vca_find((IntPtr)data, bytes.Length, (IntPtr)(&id)), "Audio VCA lookup failed");
        return new AudioVCA(id);
    }

    public static unsafe IReadOnlyList<AudioBus> GetAllBuses()
    {
        int count = NativeMethods.acacia_audio_mixer_get_bus_count();
        if (count < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio bus enumeration failed"));
        var buses = new AudioBus[count];
        for (uint index = 0; index < count; index++)
        {
            uint id;
            AudioInterop.Check(NativeMethods.acacia_audio_mixer_get_bus_at(index, (IntPtr)(&id)), "Audio bus enumeration failed");
            buses[index] = GetBus(new AudioBusId(id));
        }
        return buses;
    }

    public static IReadOnlyList<AudioVCA> GetAllVCAs()
    {
        int count = NativeMethods.acacia_audio_vca_count();
        if (count < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio VCA enumeration failed"));
        var vcas = new AudioVCA[count];
        for (uint id = 0; id < count; id++)
            vcas[id] = new AudioVCA(id);
        return vcas;
    }
}
