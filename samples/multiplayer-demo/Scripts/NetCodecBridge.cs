// Glue between the source-generator-emitted {Type}_Net codec classes
// and Acacia.Engine.NetTypeRegistry -- or rather, an attempt at glue.
//
// The NetworkingGenerator emits `ChatMessage_Net.Encode(in T) -> byte[]`
// and `ChatMessage_Net.Decode(ReadOnlySpan<byte>) -> T`, but it does
// NOT call `NetTypeRegistry.Register<T>(...)` from its `RegisterAll`
// module initializer (only the FFI-side `acacia_net_register_send/recv`
// gets called).
//
// Worse: `NetTypeRegistry` is declared `internal` inside Acacia.Engine
// (see `dotnet/Acacia/Engine/NetSession.cs` line 877), and the engine's
// `InternalsVisibleTo` only covers `Acacia.Engine.Tests` and
// `ScriptTestAssembly`. So a third-party game cannot register its own
// codecs as a workaround.
//
// Net effect on the demo: every `Network.Send<T>` and `Network.OnMessage<T>`
// call throws `InvalidOperationException("T was not registered with the
// network type registry")`. We log a one-shot diagnostic and continue.
// REPORT.md "API gaps" #6 and #7 cover this in detail.

using System;
using Acacia.Engine;

namespace Acacia.Samples.MultiplayerDemo;

internal static class NetCodecBridge
{
    /// <summary>
    /// Probe whether NetTypeRegistry is callable. Always returns false on
    /// the current pipeline; emits a one-line diagnostic so the failure is
    /// visible in the demo log.
    /// </summary>
    public static void DiagnoseCodecGap()
    {
        // Try the generated codec classes -- these *do* exist and *do*
        // produce valid bincode bytes. We just can't wire them into the
        // dispatch table that Network.Send<T> consults.
        var msg = new ChatMessage { Sender = "probe", Text = "hi" };
        byte[] bytes;
        try
        {
            bytes = Acacia.Engine.Generated.ChatMessage_Net.Encode(in msg);
        }
        catch (Exception ex)
        {
            Log.Error($"[NetCodecBridge] generated ChatMessage_Net.Encode threw: {ex.Message}");
            return;
        }

        Log.Info($"[NetCodecBridge] generated ChatMessage_Net.Encode produced {bytes.Length} bytes " +
                 $"(sample: {BitConverter.ToString(bytes, 0, Math.Min(16, bytes.Length))})");

        // Round-trip through Decode.
        ChatMessage back;
        try
        {
            back = Acacia.Engine.Generated.ChatMessage_Net.Decode(bytes);
        }
        catch (Exception ex)
        {
            Log.Error($"[NetCodecBridge] generated ChatMessage_Net.Decode threw: {ex.Message}");
            return;
        }
        if (back.Sender == msg.Sender && back.Text == msg.Text)
            Log.Info($"[NetCodecBridge] codec round-trip OK: {{Sender=\"{back.Sender}\", Text=\"{back.Text}\"}}");
        else
            Log.Error($"[NetCodecBridge] codec round-trip FAILED: " +
                      $"got {{Sender=\"{back.Sender}\", Text=\"{back.Text}\"}}");

        Log.Info("[NetCodecBridge] NOTE: Network.Send<T> still throws because " +
                 "NetTypeRegistry is internal to Acacia.Engine and the source " +
                 "generator does not call its Register<T>. See REPORT.md gap #6.");
    }
}
