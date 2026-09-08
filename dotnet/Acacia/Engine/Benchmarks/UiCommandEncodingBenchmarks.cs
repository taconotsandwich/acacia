using Acacia.Engine.UI;
using BenchmarkDotNet.Attributes;

[MemoryDiagnoser]
public class UiCommandEncodingBenchmarks
{
    private uint _kind;
    private int _argumentBytes;
    private Action<UiMessageBuilder, Span<byte>> _write = null!;

    [Params("number", "text", "style", "bindings16", "collection100")]
    public string Workload { get; set; } = "number";

    [GlobalSetup]
    public void Setup()
    {
        var text = "Health: 100 / 100 | Shield: 75 / 100 | 玩家状态: Ready";
        var fields = Enumerable.Range(0, 16).Select(i => new UiBindingWrite(new((uint)i + 1), new UiValue.Number(i))).ToArray();
        var rows = Enumerable.Range(0, 100).Select(i => new UiCollectionRecord(new(UiCollectionKeyKind.Integer, i, ""),
            [new(new(1), new UiValue.Text($"Inventory item {i}")), new(new(2), new UiValue.Integer(i))])).ToArray();
        var color = UiStyleValue.Color(1, 0.25f, 0.5f, 1);
        var cases = new (string Name, uint Kind, int Size, Action<UiMessageBuilder, Span<byte>> Write)[]
        {
            ("number", UiAbi.UiPresentationCommand.TrySetNumber, UiAbi.UiCommandTargetNumber.Size, (_, a) => {
                UiMessageBuilder.Element(a, UiAbi.UiCommandTargetNumber.element, new(9, 3));
                UiMessageBuilder.U64(a, UiAbi.UiCommandTargetNumber.number, BitConverter.DoubleToUInt64Bits(0.75));
            }),
            ("text", UiAbi.UiPresentationCommand.TrySetText, UiAbi.UiCommandTargetText.Size, (b, a) => {
                UiMessageBuilder.Element(a, UiAbi.UiCommandTargetText.element, new(9, 3));
                b.Text(a, UiAbi.UiCommandTargetText.text, text);
            }),
            ("style", UiAbi.UiPresentationCommand.TrySetStyle, UiAbi.UiCommandTargetStyle.Size, (b, a) => {
                UiMessageBuilder.Element(a, UiAbi.UiCommandTargetStyle.element, new(9, 3));
                UiMessageBuilder.U32(a, UiAbi.UiCommandTargetStyle.property, (uint)UiPropertyId.Color);
                b.Style(a, UiAbi.UiCommandTargetStyle.value, color);
            }),
            ("bindings16", UiAbi.UiPresentationCommand.ApplyBindings, UiAbi.UiCommandBindingUpdates.Size, (b, a) => {
                UiMessageBuilder.U64(a, UiAbi.UiCommandBindingUpdates.document_instance, 987);
                byte[] values = new byte[fields.Length * UiAbi.UiBindingUpdate.Size];
                for (int i = 0; i < fields.Length; i++) {
                    int at = i * UiAbi.UiBindingUpdate.Size;
                    UiMessageBuilder.U32(values, at + UiAbi.UiBindingUpdate.binding, fields[i].Binding.Value);
                    b.Value(values, at + UiAbi.UiBindingUpdate.value, fields[i].Value);
                }
                UiMessageBuilder.U32(a, UiAbi.UiCommandBindingUpdates.updates, b.Push(values, UiAbi.UiBindingUpdate.Align));
                UiMessageBuilder.U32(a, UiAbi.UiCommandBindingUpdates.updates + 4, (uint)fields.Length);
            }),
            ("collection100", UiAbi.UiPresentationCommand.ReplaceCollection, UiAbi.UiCommandCollectionRecords.Size, (b, a) => {
                UiMessageBuilder.U64(a, UiAbi.UiCommandCollectionRecords.document_instance, 987);
                UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionRecords.collection, 1);
                byte[] values = new byte[rows.Length * UiAbi.UiCollectionRecord.Size];
                for (int i = 0; i < rows.Length; i++) b.Record(values, i * UiAbi.UiCollectionRecord.Size, rows[i]);
                UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionRecords.records, b.Push(values, UiAbi.UiCollectionRecord.Align));
                UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionRecords.records + 4, (uint)rows.Length);
            }),
        };

        var item = cases.Single(item => item.Name == Workload);
        _kind = item.Kind;
        _argumentBytes = item.Size;
        _write = item.Write;
    }

    // Measure managed message construction, excluding native execution and rendering.
    [Benchmark]
    public int Encode()
    {
        using var builder = new UiMessageBuilder();
        Span<byte> arguments = stackalloc byte[_argumentBytes];
        arguments.Clear();
        UiMessageBuilder.U64(arguments, 0, 1);
        _write(builder, arguments);
        return builder.Finish(_kind, arguments).Length;
    }
}
