namespace Acacia.Engine.Audio;

/// <summary>
/// Typed handle to one VCA, a volume control shared by the buses assigned to it. The default handle names no VCA.
/// </summary>
public readonly record struct AudioVca
{
    internal AudioVca(AudioVcaId id) => Id = id;

    public AudioVcaId Id { get; }
    public unsafe string Name => AudioInterop.ReadText(Id.Value, NativeMethods.acacia_audio_vca_get_name);

    public float Volume
    {
        get
        {
            float volume = NativeMethods.acacia_audio_vca_get_volume(Id.Value);
            if (!float.IsFinite(volume) || volume < 0f)
                throw AudioException.Failure("Audio VCA volume read failed");
            return volume;
        }
        set => FadeVolumeTo(value, AudioFade.Immediate);
    }

    public void FadeVolumeTo(float volume, AudioFade fade)
    {
        AudioGuards.RequireParameter(
            float.IsFinite(volume) && volume >= 0,
            "volume",
            "must be finite and non-negative"
        );
        AudioGuards.RequireParameter(
            float.IsFinite(fade.Seconds) && fade.Seconds >= 0,
            "fade",
            "must be finite and non-negative"
        );
        AudioGuards.RequireFade(fade, nameof(fade));
        AudioInterop.Check(
            NativeMethods.acacia_audio_vca_set_volume(
                Id.Value,
                volume,
                AudioVoice.SecondsToMilliseconds(fade.Seconds),
                (byte)fade.Shape
            ),
            "Audio VCA volume change failed"
        );
    }
}
