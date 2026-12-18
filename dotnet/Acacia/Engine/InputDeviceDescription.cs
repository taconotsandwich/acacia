using Acacia.Engine.Input;

namespace Acacia.Engine;

internal readonly record struct InputDeviceDescription(
    InputDeviceLayout Layout,
    string Name,
    PlatformUserId PlatformUser = default
);
