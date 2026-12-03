using System.Numerics;

namespace Acacia.Engine;

public enum AudioListenerBlend : byte
{
    Nearest,
    Weighted,
}

public readonly record struct AudioListenerSelection(byte Mask, AudioListenerBlend Blend)
{
    public AudioListenerSelection() : this(byte.MaxValue, AudioListenerBlend.Nearest) { }

    internal void Validate()
    {
        if (Blend > AudioListenerBlend.Weighted)
            throw new ArgumentOutOfRangeException(nameof(Blend));
    }
}

public readonly record struct AudioListener
{
    public Vector3 Position { get; init; }
    public Vector3 Forward { get; init; }
    public Vector3 Up { get; init; }
    public Vector3 Velocity { get; init; }
    public float Volume { get; init; }
    public float Weight { get; init; }
    public bool Enabled { get; init; }

    public AudioListener()
    {
        Forward = Vector3.UnitZ;
        Up = Vector3.UnitY;
        Volume = Weight = 1;
        Enabled = true;
    }

    internal FfiAudioListener ToNative()
    {
        RuntimeReferenceGuards.RequireFiniteComponents(Position, nameof(Position));
        RuntimeReferenceGuards.RequireFiniteComponents(Forward, nameof(Forward));
        RuntimeReferenceGuards.RequireFiniteComponents(Up, nameof(Up));
        RuntimeReferenceGuards.RequireFiniteComponents(Velocity, nameof(Velocity));
        AudioGuards.RequireNonNegative(Volume, nameof(Volume));
        AudioGuards.RequireNonNegative(Weight, nameof(Weight));
        double forwardLength = (double)Forward.X * Forward.X + (double)Forward.Y * Forward.Y + (double)Forward.Z * Forward.Z;
        double upLength = (double)Up.X * Up.X + (double)Up.Y * Up.Y + (double)Up.Z * Up.Z;
        double x = (double)Forward.Y * Up.Z - (double)Forward.Z * Up.Y;
        double y = (double)Forward.Z * Up.X - (double)Forward.X * Up.Z;
        double z = (double)Forward.X * Up.Y - (double)Forward.Y * Up.X;
        if (forwardLength == 0 || upLength == 0 || x * x + y * y + z * z < 1e-12 * forwardLength * upLength)
            throw new ArgumentException("Listener orientation requires nonparallel, nonzero axes.");
        return new() {
            PositionX = Position.X, PositionY = Position.Y, PositionZ = Position.Z,
            ForwardX = Forward.X, ForwardY = Forward.Y, ForwardZ = Forward.Z,
            UpX = Up.X, UpY = Up.Y, UpZ = Up.Z,
            VelocityX = Velocity.X, VelocityY = Velocity.Y, VelocityZ = Velocity.Z,
            Volume = Volume, Weight = Weight, Enabled = Enabled ? (byte)1 : (byte)0,
        };
    }

    internal static AudioListener FromNative(FfiAudioListener value) => new() {
        Position = new(value.PositionX, value.PositionY, value.PositionZ),
        Forward = new(value.ForwardX, value.ForwardY, value.ForwardZ),
        Up = new(value.UpX, value.UpY, value.UpZ),
        Velocity = new(value.VelocityX, value.VelocityY, value.VelocityZ),
        Volume = value.Volume, Weight = value.Weight, Enabled = value.Enabled != 0,
    };
}

public static partial class Audio
{
    public const int MaxListeners = 8;

    /// <summary>Maximum number of distinct reverb return buses mixed concurrently.</summary>
    public const int MaxReverbBuses = 8;

    public static unsafe AudioListener? GetListener(int index)
    {
        RequireListenerIndex(index);
        FfiAudioListener value = default;
        byte present = 0;
        AudioInterop.Check(NativeMethods.acacia_audio_get_listener((uint)index, (IntPtr)(&value), (IntPtr)(&present)), "Listener read failed");
        return present != 0 ? AudioListener.FromNative(value) : null;
    }

    public static unsafe void SetListener(int index, AudioListener? listener)
    {
        RequireListenerIndex(index);
        FfiAudioListener value = listener?.ToNative() ?? default;
        AudioInterop.Check(NativeMethods.acacia_audio_set_listener((uint)index, listener.HasValue ? (IntPtr)(&value) : IntPtr.Zero), "Listener update failed");
    }

    public static unsafe AudioListener?[] Listeners
    {
        get
        {
            FfiAudioListener* values = stackalloc FfiAudioListener[MaxListeners];
            byte mask = 0;
            AudioInterop.Check(NativeMethods.acacia_audio_get_listeners((IntPtr)values, MaxListeners, (IntPtr)(&mask)), "Listener snapshot failed");
            var result = new AudioListener?[MaxListeners];
            for (int index = 0; index < MaxListeners; index++)
                if ((mask & (1 << index)) != 0) result[index] = AudioListener.FromNative(values[index]);
            return result;
        }
    }

    internal static void RequireListenerIndex(int index)
    {
        if (index < 0 || index >= MaxListeners) throw new ArgumentOutOfRangeException(nameof(index));
    }
}

public readonly partial struct AudioVoice
{
    public unsafe AudioListenerSelection Listeners
    {
        get
        {
            ThrowIfInvalid();
            byte mask = 0, blend = 0;
            AudioInterop.Check(NativeMethods.acacia_audio_voice_get_listeners(Id.NativeValue, (IntPtr)(&mask), (IntPtr)(&blend)), "Voice listener read failed");
            return new(mask, (AudioListenerBlend)blend);
        }
        set
        {
            value.Validate();
            ThrowIfInvalid();
            AudioInterop.Check(NativeMethods.acacia_audio_voice_set_listeners(Id.NativeValue, value.Mask, (byte)value.Blend), "Voice listener update failed");
        }
    }
}
