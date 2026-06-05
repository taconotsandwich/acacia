namespace Acacia.Engine.Cinemachine;

/// <summary>
/// Bitmask that pairs virtual cameras with camera brains. A virtual camera broadcasts
/// on its <see cref="VirtualCamera3D.OutputChannel"/> (or
/// <see cref="VirtualCamera2D.OutputChannel"/>). A brain considers a vcam only when the
/// two masks share at least one bit — i.e.
/// <c>(vcam.OutputChannel &amp; brain.ChannelMask) != 0</c>.
/// <para>
/// In a single-brain setup both sides default to <see cref="Default"/>, so all vcams
/// are visible to the one brain and existing behaviour is unchanged.
/// </para>
/// <para>
/// For split-screen or picture-in-picture, assign each group of vcams a distinct
/// channel (e.g. <see cref="Channel01"/>, <see cref="Channel02"/>) and give each brain
/// a matching <c>ChannelMask</c>. Brains that should see all vcams can combine multiple
/// flags: <c>Channel01 | Channel02</c>.
/// </para>
/// </summary>
[System.Flags]
public enum CameraChannel : uint
{
    /// <summary>The shared default channel. Single-brain setups use this exclusively.</summary>
    Default = 1u << 0,

    /// <summary>Channel 1 — use for the first split-screen viewport.</summary>
    Channel01 = 1u << 1,

    /// <summary>Channel 2.</summary>
    Channel02 = 1u << 2,

    /// <summary>Channel 3.</summary>
    Channel03 = 1u << 3,

    /// <summary>Channel 4.</summary>
    Channel04 = 1u << 4,

    /// <summary>Channel 5.</summary>
    Channel05 = 1u << 5,

    /// <summary>Channel 6.</summary>
    Channel06 = 1u << 6,

    /// <summary>Channel 7.</summary>
    Channel07 = 1u << 7,

    /// <summary>Channel 8.</summary>
    Channel08 = 1u << 8,

    /// <summary>Channel 9.</summary>
    Channel09 = 1u << 9,

    /// <summary>Channel 10.</summary>
    Channel10 = 1u << 10,

    /// <summary>Channel 11.</summary>
    Channel11 = 1u << 11,

    /// <summary>Channel 12.</summary>
    Channel12 = 1u << 12,

    /// <summary>Channel 13.</summary>
    Channel13 = 1u << 13,

    /// <summary>Channel 14.</summary>
    Channel14 = 1u << 14,

    /// <summary>Channel 15.</summary>
    Channel15 = 1u << 15,
}
