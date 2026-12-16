namespace Acacia.Engine.Networking;

internal readonly record struct NetLifecycleEvent(
    NetLifecycleEventKind Kind,
    ClientId Connection,
    bool HasConnection,
    byte DisconnectReason,
    string Detail = "",
    bool DetailTruncated = false
);
