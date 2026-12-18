using Acacia.Engine.Input;

namespace Acacia.Engine.Audio;

/// <summary>The direction a device entry describes; duplex hardware appears once per kind under the same id.</summary>
public enum AudioDeviceKind : byte
{
    Input = 0,
    Output = 1,
}
