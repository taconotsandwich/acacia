using System.Numerics;

namespace Acacia.Engine.Networking;

public static partial class Network
{
    public static class Interest
    {
        public static void SetView(ClientId client, Vector3 origin, float radius) =>
            NetStatus.ThrowIfError(
                NativeMethods.acacia_net_interest_view(client.Raw, 1, origin.X, origin.Y, origin.Z, radius),
                "acacia_net_interest_view"
            );

        public static void SetExplicit(ClientId client) =>
            NetStatus.ThrowIfError(
                NativeMethods.acacia_net_interest_view(client.Raw, 0, 0, 0, 0, 0),
                "acacia_net_interest_view"
            );

        public static void Track(Node node, Vector3 position, NetworkVisibility visibility = NetworkVisibility.Spatial)
        {
            ArgumentNullException.ThrowIfNull(node);
            NetStatus.ThrowIfError(
                NativeMethods.acacia_net_interest_track(
                    node.Inner,
                    position.X,
                    position.Y,
                    position.Z,
                    (byte)visibility
                ),
                "acacia_net_interest_track"
            );
        }

        public static void Untrack(Node node)
        {
            ArgumentNullException.ThrowIfNull(node);
            NetStatus.ThrowIfError(
                NativeMethods.acacia_net_interest_untrack(node.Inner),
                "acacia_net_interest_untrack"
            );
        }

        public static void Subscribe(ClientId client, Node node, bool subscribed = true)
        {
            ArgumentNullException.ThrowIfNull(node);
            NetStatus.ThrowIfError(
                NativeMethods.acacia_net_interest_subscribe(client.Raw, node.Inner, subscribed ? (byte)1 : (byte)0),
                "acacia_net_interest_subscribe"
            );
        }
    }
}
