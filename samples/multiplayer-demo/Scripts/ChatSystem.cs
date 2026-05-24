// W8 multiplayer-demo: free-standing message channel.
//
// Exercises:
//   - [NetMessage] struct with a `string` field. The NetworkingGenerator
//     emits ChatMessage_Net.Encode / Decode through the bincode helpers
//     (length-prefixed UTF-8 for the string).
//   - Network.Send / Network.OnMessage round-trip.
//   - Sending to SendTarget.All from the server side, and to the server
//     (SendTarget.Server) from the client side.

using System;
using System.Collections.Generic;
using Acacia.Engine;

namespace Acacia.Samples.MultiplayerDemo;

[NetMessage]
public struct ChatMessage : INetMessage
{
    public string Sender;
    public string Text;
}

public sealed class ChatSystem
{
    private readonly List<(ClientId From, ChatMessage Msg)> _received = new();
    private IDisposable? _subscription;

    public IReadOnlyList<(ClientId From, ChatMessage Msg)> Received
    {
        get { lock (_received) return _received.ToArray(); }
    }

    public void Start()
    {
        _subscription = Network.OnMessage<ChatMessage>(OnChat);
        Log.Info("[ChatSystem] subscribed to ChatMessage stream");
    }

    public void Stop()
    {
        _subscription?.Dispose();
        _subscription = null;
        Log.Info("[ChatSystem] unsubscribed");
    }

    private void OnChat(ClientId from, ChatMessage msg)
    {
        lock (_received) _received.Add((from, msg));
        Log.Info($"[ChatSystem] <- from {from} \"{msg.Sender}: {msg.Text}\"");
    }

    private bool _warnedBroadcast;
    private bool _warnedSendToServer;

    /// <summary>Broadcast chat from the server.</summary>
    public void Broadcast(string sender, string text)
    {
        var msg = new ChatMessage { Sender = sender, Text = text };
        try
        {
            Network.Send(in msg, SendTarget.All, ChannelKind.ReliableOrdered);
            Log.Info($"[ChatSystem] -> All \"{sender}: {text}\"");
        }
        catch (Exception ex)
        {
            if (!_warnedBroadcast) { _warnedBroadcast = true; Log.Warn($"[ChatSystem] Broadcast failed (logged once): {ex.Message}"); }
        }
    }

    /// <summary>Send chat from a client toward the server.</summary>
    public void SendToServer(string sender, string text)
    {
        var msg = new ChatMessage { Sender = sender, Text = text };
        try
        {
            Network.Send(in msg, SendTarget.Server, ChannelKind.ReliableOrdered);
            Log.Info($"[ChatSystem] -> Server \"{sender}: {text}\"");
        }
        catch (Exception ex)
        {
            if (!_warnedSendToServer) { _warnedSendToServer = true; Log.Warn($"[ChatSystem] SendToServer failed (logged once): {ex.Message}"); }
        }
    }
}
