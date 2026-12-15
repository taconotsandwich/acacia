using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

public enum AudioAmbisonicFormat : byte
{
    Ambix,
    Fuma,
}

/// <summary>An ambisonic order from first (1) to fifth (5), mirroring Rust <c>AmbisonicOrder</c>.</summary>
public readonly record struct AmbisonicOrder
{
    public byte Value { get; }

    public AmbisonicOrder() => Value = 1;

    public AmbisonicOrder(byte value)
    {
        if (value is < 1 or > 5)
            throw new ArgumentOutOfRangeException(nameof(value), value, "Ambisonic order must be between 1 and 5.");
        Value = value;
    }

    public ushort ChannelCount
    {
        get
        {
            Validate();
            ushort side = (ushort)(Value + 1);
            return (ushort)(side * side);
        }
    }

    public void Validate()
    {
        if (Value is < 1 or > 5)
            throw new ArgumentOutOfRangeException(nameof(Value), Value, "Ambisonic order must be between 1 and 5.");
    }

    /// <summary>Encodes mono at a direction in the Ambisonics axes: X forward, Y left, Z up.</summary>
    public AudioChannelMixMatrix EncodingMatrix(Vector3 direction) => AudioSoundfield.EncodingMatrix(this, direction);

    /// <summary>Decodes an ACN/SN3D soundfield to named speakers.</summary>
    public AudioChannelMixMatrix DecodingMatrix(AudioSpeakerLayout output) =>
        AudioSoundfield.DecodingMatrix(this, output);

    /// <summary>
    /// Decodes an ACN/SN3D soundfield to named speakers with an active rotation in the Ambisonics axes.
    /// </summary>
    public AudioChannelMixMatrix RotatedDecodingMatrix(AudioSpeakerLayout output, Quaternion rotation) =>
        AudioSoundfield.DecodingMatrix(this, output, rotation);
}

public static class AudioAmbisonics
{
    public static unsafe AudioChannelMixMatrix EncodingMatrix(AudioAmbisonicFormat format, Vector3 direction)
    {
        float[] gains = new float[4];
        fixed (float* pointer = gains)
            AudioInterop.Check(NativeMethods.acacia_audio_ambisonic_encoding_matrix((byte)format, direction.X, direction.Y, direction.Z, (IntPtr)pointer, 4), "Ambisonic encoding matrix failed");
        return new(1, 4, gains);
    }

    public static unsafe AudioChannelMixMatrix ConversionMatrix(AudioAmbisonicFormat source, AudioAmbisonicFormat destination)
    {
        float[] gains = new float[16];
        fixed (float* pointer = gains)
            AudioInterop.Check(NativeMethods.acacia_audio_ambisonic_conversion_matrix((byte)source, (byte)destination, (IntPtr)pointer, 16), "Ambisonic conversion matrix failed");
        return new(4, 4, gains);
    }

    public static unsafe AudioChannelMixMatrix RotationMatrix(AudioAmbisonicFormat format, Quaternion rotation)
    {
        float[] gains = new float[16];
        fixed (float* pointer = gains)
            AudioInterop.Check(NativeMethods.acacia_audio_ambisonic_rotation_matrix((byte)format, rotation.X, rotation.Y, rotation.Z, rotation.W, (IntPtr)pointer, 16), "Ambisonic rotation matrix failed");
        return new(4, 4, gains);
    }

    public static unsafe AudioChannelMixMatrix DecodingMatrix(AudioAmbisonicFormat format, AudioSpeakerLayout output)
    {
        ArgumentNullException.ThrowIfNull(output);
        FfiAudioSpeakerLayout layout = output.ToNative();
        float[] gains = new float[output.Channels * 4];
        fixed (float* pointer = gains)
            AudioInterop.Check(NativeMethods.acacia_audio_ambisonic_decoding_matrix((byte)format, (IntPtr)(&layout), (IntPtr)pointer, (uint)gains.Length), "Ambisonic decoding matrix failed");
        return new(4, output.Channels, gains);
    }
}

public enum AudioAmbisonicSpace : byte { World, Listener }

public readonly record struct AudioAmbisonicOptions
{
    public AudioAmbisonicOptions() { }
    public AudioAmbisonicFormat Format { get; init; } = AudioAmbisonicFormat.Ambix;
    public AudioAmbisonicSpace Space { get; init; } = AudioAmbisonicSpace.World;
    /// <summary>Acacia coordinates: +Z forward, +Y up, +X left.</summary>
    public Quaternion Rotation { get; init; } = Quaternion.Identity;

    internal FfiAudioAmbisonicOptions ToNative()
    {
        if (!EnumGuards.IsDefined(Format)) throw new ArgumentOutOfRangeException(nameof(Format));
        if (!EnumGuards.IsDefined(Space)) throw new ArgumentOutOfRangeException(nameof(Space));
        if (!float.IsFinite(Rotation.X) || !float.IsFinite(Rotation.Y) || !float.IsFinite(Rotation.Z) || !float.IsFinite(Rotation.W)
            || Rotation == new Quaternion())
            throw new ArgumentOutOfRangeException(nameof(Rotation), "Rotation must be finite and nonzero.");
        return new() { Format = (byte)Format, Space = (byte)Space,
            RotationX = Rotation.X, RotationY = Rotation.Y, RotationZ = Rotation.Z, RotationW = Rotation.W };
    }

    internal static AudioAmbisonicOptions From(FfiAudioAmbisonicOptions value) => new() {
        Format = (AudioAmbisonicFormat)value.Format, Space = (AudioAmbisonicSpace)value.Space,
        Rotation = new(value.RotationX, value.RotationY, value.RotationZ, value.RotationW),
    };
}

internal sealed class AudioAmbisonicPins : IDisposable
{
    private System.Runtime.InteropServices.GCHandle pin;
    internal IntPtr Pointer => pin.IsAllocated ? pin.AddrOfPinnedObject() : IntPtr.Zero;
    internal AudioAmbisonicPins(AudioAmbisonicOptions? value)
    {
        if (value is { } options)
            pin = System.Runtime.InteropServices.GCHandle.Alloc(new[] { options.ToNative() }, GCHandleType.Pinned);
    }
    public void Dispose() { if (pin.IsAllocated) pin.Free(); }
}

public readonly partial struct AudioVoice
{
    public unsafe AudioAmbisonicOptions? Ambisonic
    {
        get
        {
            FfiAudioAmbisonicOptions options;
            byte present;
            ThrowIfInvalid();
            AudioInterop.Check(NativeMethods.acacia_audio_voice_get_ambisonic_options(Id.NativeValue, (IntPtr)(&options), (IntPtr)(&present)), "Ambisonic options query failed");
            return present == 0 ? null : AudioAmbisonicOptions.From(options);
        }
    }

    public Quaternion AmbisonicRotation
    {
        get => Ambisonic?.Rotation ?? throw new InvalidOperationException("Voice is not ambisonic.");
        set
        {
            _ = new AudioAmbisonicOptions { Rotation = value }.ToNative();
            ThrowIfInvalid();
            AudioInterop.Check(NativeMethods.acacia_audio_voice_set_ambisonic_rotation(Id.NativeValue, value.X, value.Y, value.Z, value.W), "Ambisonic rotation failed");
        }
    }
}
