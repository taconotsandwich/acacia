#nullable enable

namespace Acacia.Engine.Animation3D;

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
}
