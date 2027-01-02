namespace Acacia.Engine.Audio;

/// <summary>
/// An installed modulator. Replacing or clearing its slot, retiring its target effect, applying a voice preset or
/// retiring its owner invalidates it. Event handles survive stop/start.
/// </summary>
public readonly struct AudioModulation : IEquatable<AudioModulation>
{
    private readonly FfiAudioModulatorHandle _handle;

    private AudioModulation(FfiAudioModulatorHandle handle) => _handle = handle;

    internal static AudioModulation? FromNative(FfiAudioModulatorHandle handle) => handle.Id == 0 ? null : new(handle);

    public AudioModulatorOwner Owner => (AudioModulatorOwner)_handle.Kind;

    /// <summary>The voice the modulator is installed on, or null when another owner has it.</summary>
    public AudioVoiceId? Voice => Owner == AudioModulatorOwner.Voice ? new AudioVoiceId(_handle.Owner) : null;

    /// <summary>The bus the modulator is installed on, or null when another owner has it.</summary>
    public AudioBusId? Bus => Owner == AudioModulatorOwner.Bus ? new AudioBusId(_handle.Owner) : null;

    public int Slot => _handle.Slot;

    private FfiAudioModulatorHandle RequireHandle()
    {
        if (_handle.Id == 0)
            throw new InvalidOperationException("Modulator handle is invalid");
        return _handle;
    }

    /// <summary>
    /// The accepted settings. Reading a stale handle throws; this does not read the render thread's phase.
    /// </summary>
    public unsafe AudioModulator Definition
    {
        get
        {
            FfiAudioModulatorHandle handle = RequireHandle();
            FfiAudioModulator value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_modulator_get((IntPtr)(&handle), (IntPtr)(&value)),
                "Modulator read failed"
            );
            return AudioModulator.FromNative(value)
                ?? throw new InvalidOperationException("Modulator definition is missing");
        }
    }

    /// <summary>
    /// Reset phase, random seed and sidechain history; retrigger AHDSR even after key-off. Preserves the handle,
    /// playback position, loops and pause. Event controls affect current voices and retry delivery when the queue is
    /// full.
    /// </summary>
    public unsafe void Restart()
    {
        FfiAudioModulatorHandle handle = RequireHandle();
        AudioInterop.Check(NativeMethods.acacia_audio_modulator_restart((IntPtr)(&handle)), "Modulator restart failed");
    }

    /// <summary>
    /// Begin AHDSR release from the current level. Other source kinds reject release. Preserves source loops; event
    /// controls affect current voices without changing future starts.
    /// </summary>
    public unsafe void Release()
    {
        FfiAudioModulatorHandle handle = RequireHandle();
        AudioInterop.Check(NativeMethods.acacia_audio_modulator_release((IntPtr)(&handle)), "Modulator release failed");
    }

    public bool Equals(AudioModulation other) =>
        _handle.Id == other._handle.Id
        && _handle.Owner == other._handle.Owner
        && _handle.Kind == other._handle.Kind
        && _handle.Slot == other._handle.Slot;

    public override bool Equals(object? obj) => obj is AudioModulation other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(_handle.Id, _handle.Owner, _handle.Kind, _handle.Slot);

    public static bool operator ==(AudioModulation left, AudioModulation right) => left.Equals(right);

    public static bool operator !=(AudioModulation left, AudioModulation right) => !left.Equals(right);
}
