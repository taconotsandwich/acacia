namespace Acacia.Engine.Cameras;

/// <summary>
/// Bitmask that pairs virtual cameras with camera brains. A virtual camera broadcasts
/// on its <c>OutputChannel</c>. A brain considers a vcam only when the
/// two masks share at least one bit, i.e. <c>vcam.OutputChannel.Overlaps(brain.ChannelMask)</c>.
/// <para>
/// In a single-brain setup both sides default to <see cref="Default"/>, so all vcams
/// are visible to the one brain.
/// </para>
/// <para>
/// For split-screen or picture-in-picture, assign each group of vcams a distinct
/// channel (e.g. <see cref="Channel01"/>, <see cref="Channel02"/>) and give each brain
/// a matching <c>ChannelMask</c>. Brains that should see several groups combine
/// channels: <c>Channel01 | Channel02</c>.
/// </para>
/// </summary>
public readonly record struct CameraChannel(uint Value)
{
    /// <summary>The shared default channel. Single-brain setups use this exclusively.</summary>
    public static CameraChannel Default => new(1u << 0);

    /// <summary>Channel 1, for the first split-screen viewport.</summary>
    public static CameraChannel Channel01 => new(1u << 1);

    /// <summary>Channel 2.</summary>
    public static CameraChannel Channel02 => new(1u << 2);

    /// <summary>Channel 3.</summary>
    public static CameraChannel Channel03 => new(1u << 3);

    /// <summary>Channel 4.</summary>
    public static CameraChannel Channel04 => new(1u << 4);

    /// <summary>Channel 5.</summary>
    public static CameraChannel Channel05 => new(1u << 5);

    /// <summary>Channel 6.</summary>
    public static CameraChannel Channel06 => new(1u << 6);

    /// <summary>Channel 7.</summary>
    public static CameraChannel Channel07 => new(1u << 7);

    /// <summary>Channel 8.</summary>
    public static CameraChannel Channel08 => new(1u << 8);

    /// <summary>Channel 9.</summary>
    public static CameraChannel Channel09 => new(1u << 9);

    /// <summary>Channel 10.</summary>
    public static CameraChannel Channel10 => new(1u << 10);

    /// <summary>Channel 11.</summary>
    public static CameraChannel Channel11 => new(1u << 11);

    /// <summary>Channel 12.</summary>
    public static CameraChannel Channel12 => new(1u << 12);

    /// <summary>Channel 13.</summary>
    public static CameraChannel Channel13 => new(1u << 13);

    /// <summary>Channel 14.</summary>
    public static CameraChannel Channel14 => new(1u << 14);

    /// <summary>Channel 15.</summary>
    public static CameraChannel Channel15 => new(1u << 15);

    /// <summary>Every defined channel: <see cref="Default"/> and Channel01 through Channel15.</summary>
    internal static CameraChannel All => new(0xFFFFu);

    /// <summary>True when this mask and <paramref name="other"/> share at least one channel.</summary>
    public bool Overlaps(CameraChannel other) => (Value & other.Value) != 0;

    public static CameraChannel operator |(CameraChannel left, CameraChannel right) => new(left.Value | right.Value);

    public static CameraChannel operator &(CameraChannel left, CameraChannel right) => new(left.Value & right.Value);

    public static implicit operator uint(CameraChannel channel) => channel.Value;

    public static implicit operator CameraChannel(uint channel) => new(channel);
}
