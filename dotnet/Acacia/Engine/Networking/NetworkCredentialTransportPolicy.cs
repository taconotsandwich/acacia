#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING

namespace Acacia.Engine.Networking;

public enum NetworkCredentialTransportPolicy : byte
{
    RequireEncryption = 0,
    AllowUnencryptedLocalDevelopment = 1,
}
#endif
