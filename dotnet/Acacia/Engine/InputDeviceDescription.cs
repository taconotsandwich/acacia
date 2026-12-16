namespace Acacia.Engine;

public readonly record struct InputDeviceDescription(
    InputDeviceLayout Layout,
    string Name,
    PlatformUserId PlatformUser = default
);
