using System.Collections.Immutable;

namespace Acacia.Engine.UI;

internal static partial class UIWire
{
    internal sealed record Result
    {
        internal UICommandError? Error { get; init; }
        internal bool Success => Error is null;
        internal UIValue Value { get; init; } = UIValue.None.Instance;
        internal UIElementId? Element { get; init; }
        internal bool Boolean { get; init; }
        internal UIPresentationHit Hit { get; init; }
        internal uint State { get; init; }
        internal ulong Document { get; init; }
        internal UIPropertyValue? Property { get; init; }
        internal ImmutableArray<UIElementId> Elements { get; init; } = ImmutableArray<UIElementId>.Empty;
        internal UIListenerId? Listener { get; init; }
    }

    internal static Result DecodeResult(ReadOnlySpan<byte> message)
    {
        var envelope = Envelope.Read(message, UIAbi.UIMessageRootKind.DirectResult, UIAbi.UIDirectResult.Size);
        var root = message.Slice((int)envelope.RootOffset, UIAbi.UIDirectResult.Size);
        if (ReadU32(root, 4) != 1)
            throw Malformed("direct call must return one result");
        var result = ArenaSlice(
            message,
            envelope,
            "result",
            ReadU32(root, 0),
            (uint)UIAbi.UICommandResult.Size,
            UIAbi.UICommandResult.Align
        );
        if (ReadU64(result, UIAbi.UICommandResult.command) != 1)
            throw Malformed("result names another command");
        var error = result.Slice(UIAbi.UICommandResult.error, UIAbi.UIOptionCommandError.Size);
        var value = result.Slice(UIAbi.UICommandResult.value, UIAbi.UICommandResultValue.Size);
        uint kind = ReadEnum(value, 0, UIAbi.UICommandResultValue.Listener, "result kind");
        RequireZero(value[4..UIAbi.UICommandResultValue.Payload], "result reserved bytes");
        var data = value[UIAbi.UICommandResultValue.Payload..];
        int activeBytes = kind switch
        {
            UIAbi.UICommandResultValue.None => 0,
            UIAbi.UICommandResultValue.Value => UIAbi.UIValue.Size,
            UIAbi.UICommandResultValue.Element => UIAbi.UIElementId.Size,
            UIAbi.UICommandResultValue.Boolean => 4,
            UIAbi.UICommandResultValue.Binding => UIAbi.UIBindingReadback.Size,
            UIAbi.UICommandResultValue.HitTest => UIAbi.UIPresentationHit.Size,
            UIAbi.UICommandResultValue.State => 4,
            UIAbi.UICommandResultValue.DocumentInstance => 8,
            UIAbi.UICommandResultValue.Property => UIAbi.UIPropertyValue.Size,
            UIAbi.UICommandResultValue.Elements => UIAbi.UISliceRef.Size,
            UIAbi.UICommandResultValue.Listener => 8,
            _ => throw Malformed("unknown result kind"),
        };
        RequireZero(data[activeBytes..], "result payload");
        if (ReadPresence(error, "command error"))
        {
            if (kind != UIAbi.UICommandResultValue.None)
                throw Malformed("refused command carried a value");
            RequireZero(data, "refused result");
            return new Result
            {
                Error = (UICommandError)ReadEnum(
                    error,
                    UIAbi.UIOptionCommandError.value,
                    (uint)UICommandError.PropertyNotReadable,
                    "command error"
                ),
            };
        }
        RequireZero(error[UIAbi.UIOptionCommandError.value..], "absent command error");
        return kind switch
        {
            UIAbi.UICommandResultValue.None => new(),
            UIAbi.UICommandResultValue.Value => new()
            {
                Value = ReadValue(message, envelope, data[..UIAbi.UIValue.Size]),
            },
            UIAbi.UICommandResultValue.Element => new() { Element = ReadElementId(data[..UIAbi.UIElementId.Size]) },
            UIAbi.UICommandResultValue.Boolean => new() { Boolean = ReadBool(data, 0, "result boolean") },
            UIAbi.UICommandResultValue.Binding => new()
            {
                Value = ReadValue(message, envelope, data.Slice(UIAbi.UIBindingReadback.value, UIAbi.UIValue.Size)),
            },
            UIAbi.UICommandResultValue.HitTest => new()
            {
                Hit = new UIPresentationHit(
                    ReadU64(data, UIAbi.UIPresentationHit.window),
                    ReadOptionalElementId(data.Slice(UIAbi.UIPresentationHit.element, UIAbi.UIOptionElementId.Size)),
                    new(
                        ReadF32(data, UIAbi.UIPresentationHit.window_x, "window x"),
                        ReadF32(data, UIAbi.UIPresentationHit.window_y, "window y")
                    ),
                    new(
                        ReadF32(data, UIAbi.UIPresentationHit.local_x, "local x"),
                        ReadF32(data, UIAbi.UIPresentationHit.local_y, "local y")
                    )
                ),
            },
            UIAbi.UICommandResultValue.State => new() { State = ReadU32(data, 0) },
            UIAbi.UICommandResultValue.DocumentInstance => new() { Document = ReadU64(data, 0) },
            UIAbi.UICommandResultValue.Property => new()
            {
                Property = ReadPropertyValue(message, envelope, data[..UIAbi.UIPropertyValue.Size]),
            },
            UIAbi.UICommandResultValue.Elements => new()
            {
                Elements = ReadElementIds(message, envelope, data[..UIAbi.UISliceRef.Size]),
            },
            UIAbi.UICommandResultValue.Listener => new() { Listener = new UIListenerId(ReadU64(data, 0)) },
            _ => throw Malformed("unknown result kind"),
        };
    }

    private static ImmutableArray<UIElementId> ReadElementIds(
        ReadOnlySpan<byte> message,
        Envelope envelope,
        ReadOnlySpan<byte> reference
    )
    {
        uint offset = ReadU32(reference, UIAbi.UISliceRef.offset);
        uint count = ReadU32(reference, UIAbi.UISliceRef.count);
        if (count > MaxListCount)
            throw Malformed($"an element list of {count} is longer than the ABI allows");
        var bytes = ArenaSlice(
            message,
            envelope,
            "element list",
            offset,
            count * (uint)UIAbi.UIElementId.Size,
            UIAbi.UIElementId.Align
        );
        var elements = ImmutableArray.CreateBuilder<UIElementId>((int)count);
        for (int index = 0; index < count; index++)
            elements.Add(ReadElementId(bytes.Slice(index * UIAbi.UIElementId.Size, UIAbi.UIElementId.Size)));
        return elements.MoveToImmutable();
    }
}
