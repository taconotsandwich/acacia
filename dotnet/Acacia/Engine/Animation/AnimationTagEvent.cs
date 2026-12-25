#nullable enable

namespace Acacia.Engine.Animation;

public sealed record AnimationTagEvent(
    Node? Entity,
    string TagName,
    TagEventType EventType,
    IReadOnlyDictionary<string, TagPayloadValue> Payload
)
{
    internal static readonly IReadOnlyDictionary<string, TagPayloadValue> EmptyPayload =
        new System.Collections.ObjectModel.ReadOnlyDictionary<string, TagPayloadValue>(
            new Dictionary<string, TagPayloadValue>()
        );

    internal static void DispatchEngineEvent(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        var reader = new ArenaSpanReader(payload);
        string tagName = reader.ReadString();
        uint count = reader.ReadU32();
        IReadOnlyDictionary<string, TagPayloadValue> map;
        if (count == 0)
        {
            map = EmptyPayload;
        }
        else
        {
            var dict = new Dictionary<string, TagPayloadValue>(checked((int)count), StringComparer.Ordinal);
            for (uint i = 0; i < count; i++)
            {
                string key = reader.ReadString();
                byte kind = reader.ReadU8();
                TagPayloadValue value = kind switch
                {
                    0 => new TagPayloadValue.Float(reader.ReadF32()),
                    1 => new TagPayloadValue.Int(reader.ReadI32()),
                    2 => new TagPayloadValue.Bool(reader.ReadU8() != 0),
                    3 => new TagPayloadValue.String(reader.ReadString()),
                    4 => new TagPayloadValue.Vector3(
                        new System.Numerics.Vector3(reader.ReadF32(), reader.ReadF32(), reader.ReadF32())
                    ),
                    5 => new TagPayloadValue.AssetRef(new AssetId(new Guid(reader.ReadBytes(16), bigEndian: true))),
                    _ => throw new InvalidDataException($"Unknown animation tag payload value kind {kind}."),
                };
                dict[key] = value;
            }
            map = new System.Collections.ObjectModel.ReadOnlyDictionary<string, TagPayloadValue>(dict);
        }
        var eventType = evt.Phase == (byte)EngineEventPhase.Start ? TagEventType.Enter : TagEventType.Exit;
        Node? node = EngineEventDispatcher.TryLiveNode(evt.SourceEntity);
        var tagEvent = new AnimationTagEvent(node, tagName, eventType, map);
        Events.Send(tagEvent);
        if (node is not null)
        {
            Events.SendTo(node, tagEvent);
        }
    }
}
