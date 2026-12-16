namespace Acacia.Engine.Networking;

internal readonly record struct NetLifecycleEvent(
    NetLifecycleEventKind Kind,
    ConnectionId Connection,
    bool HasConnection,
    byte DisconnectReason,
    string Detail = "",
    bool DetailTruncated = false
);
