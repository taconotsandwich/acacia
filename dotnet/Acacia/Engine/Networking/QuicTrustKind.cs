namespace Acacia.Engine.Networking;

internal enum QuicTrustKind : byte
{
    WebPki,
    CustomRoots,
    PinnedCertificate,
}
