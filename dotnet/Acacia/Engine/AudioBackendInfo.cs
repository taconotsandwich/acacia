using Acacia.Engine.Audio;
using Acacia.Engine.Input;

namespace Acacia.Engine;

/// <summary>
/// Build support and current host availability. Opening a device can still fail because of permissions, server state or
/// device ownership.
/// </summary>
internal readonly record struct AudioBackendInfo(
    AudioBackend Backend,
    bool Compiled,
    bool Available,
    bool IsDefault,
    bool Input,
    bool Output,
    bool ServerControlsRateAndBuffer,
    bool SharedDuplexRateAndBuffer,
    bool ExternalPortRouting
);
