namespace Acacia.Engine;

public sealed class AudioVCA : IEquatable<AudioVCA>
{
    internal AudioVCA(uint id) => Id = id;

    public uint Id { get; }
    public unsafe string Name => AudioInterop.ReadText(Id, NativeMethods.acacia_audio_vca_get_name);

    public float Volume
    {
        get
        {
            float volume = NativeMethods.acacia_audio_vca_get_volume(Id);
            if (!float.IsFinite(volume) || volume < 0f)
                throw new InvalidOperationException(NativeErrors.Describe("Audio VCA volume read failed"));
            return volume;
        }
        set => FadeVolumeTo(value, AudioFade.Immediate);
    }

    public void FadeVolumeTo(float volume, AudioFade fade)
    {
        AudioGuards.RequireNonNegative(volume, nameof(volume));
        AudioGuards.RequireFade(fade, nameof(fade));
        AudioInterop.Check(
            NativeMethods.acacia_audio_vca_set_volume(
                Id,
                volume,
                AudioVoice.SecondsToMilliseconds(fade.Seconds),
                (byte)fade.Shape
            ),
            "Audio VCA volume change failed"
        );
    }

    public bool Equals(AudioVCA? other) => other is not null && Id == other.Id;

    public override bool Equals(object? obj) => obj is AudioVCA other && Equals(other);

    public override int GetHashCode() => Id.GetHashCode();

    public static bool operator ==(AudioVCA? left, AudioVCA? right) => left?.Equals(right) ?? right is null;

    public static bool operator !=(AudioVCA? left, AudioVCA? right) => !(left == right);
}
