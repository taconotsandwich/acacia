using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Launcher;
using Acacia.Editor.World;
using Acacia.Editor.Undo;
using Acacia.Editor.Viewports;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor;

[JsonConverter(typeof(EditorHostWireValueJsonConverter))]
internal sealed class EditorHostWireValue
{
    private EditorHostWireValue(EditorHostWireValueKind kind, object? value)
    {
        Kind = kind;
        Value = value;
    }

    public EditorHostWireValueKind Kind { get; }

    public object? Value { get; }

    public static EditorHostWireValue Null() => new(EditorHostWireValueKind.Null, null);

    public static EditorHostWireValue Bool(bool value) => new(EditorHostWireValueKind.Bool, value);

    public static EditorHostWireValue I64(long value) => new(EditorHostWireValueKind.I64, value);

    public static EditorHostWireValue U64(ulong value) => new(EditorHostWireValueKind.U64, value);

    public static EditorHostWireValue F64(double value) => new(EditorHostWireValueKind.F64, value);

    public static EditorHostWireValue String(string value) => new(EditorHostWireValueKind.String, value);

    public static EditorHostWireValue List(IReadOnlyList<EditorHostWireValue> value) =>
        new(EditorHostWireValueKind.List, value);

    public static EditorHostWireValue Object(IReadOnlyDictionary<string, EditorHostWireValue> value) =>
        new(EditorHostWireValueKind.Object, value);

    public string AsString() =>
        Value as string
            ?? throw new InvalidOperationException($"expected string, got {Kind}");

    public bool AsBool() =>
        Value is bool typed
            ? typed
            : throw new InvalidOperationException($"expected bool, got {Kind}");

    public long AsI64() =>
        Value switch
        {
            long typed => typed,
            ulong typed when typed <= long.MaxValue => checked((long)typed),
            _ => throw new InvalidOperationException($"expected integer, got {Kind}"),
        };

    public ulong AsU64() =>
        Value switch
        {
            ulong typed => typed,
            long typed when typed >= 0 => checked((ulong)typed),
            _ => throw new InvalidOperationException($"expected unsigned integer, got {Kind}"),
        };

    public double AsF64() =>
        Value switch
        {
            double typed => typed,
            long typed => typed,
            ulong typed => typed,
            _ => throw new InvalidOperationException($"expected number, got {Kind}"),
        };

    public IReadOnlyList<EditorHostWireValue> AsList() =>
        Value as IReadOnlyList<EditorHostWireValue>
            ?? throw new InvalidOperationException($"expected list, got {Kind}");

    public IReadOnlyDictionary<string, EditorHostWireValue> AsObject() =>
        Value as IReadOnlyDictionary<string, EditorHostWireValue>
            ?? throw new InvalidOperationException($"expected object, got {Kind}");
}
