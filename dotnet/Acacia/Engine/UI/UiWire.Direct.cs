using System.Collections.Immutable;

namespace Acacia.Engine.UI;

internal static partial class UiWire
{
    internal sealed record Result
    {
        internal UiCommandError? Error { get; init; }
        internal bool Success => Error is null;
        internal UiValue Value { get; init; } = UiValue.None.Instance;
        internal UiElementId? Element { get; init; }
        internal bool Boolean { get; init; }
        internal UiPresentationHit Hit { get; init; }
        internal uint State { get; init; }
        internal ulong Document { get; init; }
        internal UiPropertyValue? Property { get; init; }
        internal ImmutableArray<UiElementId> Elements { get; init; } = ImmutableArray<UiElementId>.Empty;
        internal UiListenerId? Listener { get; init; }
    }

    internal static Result DecodeResult(ReadOnlySpan<byte> message)
    {
        var envelope = Envelope.Read(message, UiAbi.UiMessageRootKind.DirectResult, UiAbi.UiDirectResult.Size);
        var root = message.Slice((int)envelope.RootOffset, UiAbi.UiDirectResult.Size);
        if (ReadU32(root, 4) != 1) throw Malformed("direct call must return one result");
        var result = ArenaSlice(message, envelope, "result", ReadU32(root, 0), (uint)UiAbi.UiCommandResult.Size, UiAbi.UiCommandResult.Align);
        if (ReadU64(result, UiAbi.UiCommandResult.command) != 1) throw Malformed("result names another command");
        var error = result.Slice(UiAbi.UiCommandResult.error, UiAbi.UiOptionCommandError.Size);
        var value = result.Slice(UiAbi.UiCommandResult.value, UiAbi.UiCommandResultValue.Size);
        uint kind = ReadEnum(value, 0, UiAbi.UiCommandResultValue.Listener, "result kind");
        RequireZero(value[4..UiAbi.UiCommandResultValue.Payload], "result reserved bytes");
        var data = value[UiAbi.UiCommandResultValue.Payload..];
        int activeBytes = kind switch
        {
            UiAbi.UiCommandResultValue.None => 0,
            UiAbi.UiCommandResultValue.Value => UiAbi.UiValue.Size,
            UiAbi.UiCommandResultValue.Element => UiAbi.UiElementId.Size,
            UiAbi.UiCommandResultValue.Boolean => 4,
            UiAbi.UiCommandResultValue.Binding => UiAbi.UiBindingReadback.Size,
            UiAbi.UiCommandResultValue.HitTest => UiAbi.UiHitTestResult.Size,
            UiAbi.UiCommandResultValue.State => 4,
            UiAbi.UiCommandResultValue.DocumentInstance => 8,
            UiAbi.UiCommandResultValue.Property => UiAbi.UiPropertyValue.Size,
            UiAbi.UiCommandResultValue.Elements => UiAbi.UiSliceRef.Size,
            UiAbi.UiCommandResultValue.Listener => 8,
            _ => throw Malformed("unknown result kind"),
        };
        RequireZero(data[activeBytes..], "result payload");
        if (ReadPresence(error, "command error"))
        {
            if (kind != UiAbi.UiCommandResultValue.None) throw Malformed("refused command carried a value");
            RequireZero(data, "refused result");
            return new Result { Error = (UiCommandError)ReadEnum(error, UiAbi.UiOptionCommandError.value, (uint)UiCommandError.PropertyNotReadable, "command error") };
        }
        RequireZero(error[UiAbi.UiOptionCommandError.value..], "absent command error");
        return kind switch
        {
            UiAbi.UiCommandResultValue.None => new(),
            UiAbi.UiCommandResultValue.Value => new() { Value = ReadValue(message, envelope, data[..UiAbi.UiValue.Size]) },
            UiAbi.UiCommandResultValue.Element => new() { Element = ReadElementId(data[..UiAbi.UiElementId.Size]) },
            UiAbi.UiCommandResultValue.Boolean => new() { Boolean = ReadBool(data, 0, "result boolean") },
            UiAbi.UiCommandResultValue.Binding => new() { Value = ReadValue(message, envelope, data.Slice(UiAbi.UiBindingReadback.value, UiAbi.UiValue.Size)) },
            UiAbi.UiCommandResultValue.HitTest => new() { Hit = new UiPresentationHit(ReadU64(data, UiAbi.UiHitTestResult.window), ReadOptionalElementId(data.Slice(UiAbi.UiHitTestResult.element, UiAbi.UiOptionElementId.Size)), new(ReadF32(data, UiAbi.UiHitTestResult.window_x, "window x"), ReadF32(data, UiAbi.UiHitTestResult.window_y, "window y")), new(ReadF32(data, UiAbi.UiHitTestResult.local_x, "local x"), ReadF32(data, UiAbi.UiHitTestResult.local_y, "local y"))) },
            UiAbi.UiCommandResultValue.State => new() { State = ReadU32(data, 0) },
            UiAbi.UiCommandResultValue.DocumentInstance => new() { Document = ReadU64(data, 0) },
            UiAbi.UiCommandResultValue.Property => new() { Property = ReadPropertyValue(message, envelope, data[..UiAbi.UiPropertyValue.Size]) },
            UiAbi.UiCommandResultValue.Elements => new() { Elements = ReadElementIds(message, envelope, data[..UiAbi.UiSliceRef.Size]) },
            UiAbi.UiCommandResultValue.Listener => new() { Listener = new UiListenerId(ReadU64(data, 0)) },
            _ => throw Malformed("unknown result kind"),
        };
    }

    private static ImmutableArray<UiElementId> ReadElementIds(ReadOnlySpan<byte> message, Envelope envelope, ReadOnlySpan<byte> reference)
    {
        uint offset = ReadU32(reference, UiAbi.UiSliceRef.offset);
        uint count = ReadU32(reference, UiAbi.UiSliceRef.count);
        if (count > MaxListCount) throw Malformed($"an element list of {count} is longer than the ABI allows");
        var bytes = ArenaSlice(message, envelope, "element list", offset, count * (uint)UiAbi.UiElementId.Size, UiAbi.UiElementId.Align);
        var elements = ImmutableArray.CreateBuilder<UiElementId>((int)count);
        for (int index = 0; index < count; index++)
            elements.Add(ReadElementId(bytes.Slice(index * UiAbi.UiElementId.Size, UiAbi.UiElementId.Size)));
        return elements.MoveToImmutable();
    }
}
