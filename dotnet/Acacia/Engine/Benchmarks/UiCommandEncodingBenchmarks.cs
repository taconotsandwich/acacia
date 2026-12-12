using Acacia.Engine.UI;
using BenchmarkDotNet.Attributes;

[MemoryDiagnoser]
public class UiCommandEncodingBenchmarks
{
    private ulong _canvas;
    private EncodingCase _number = null!;
    private EncodingCase _text = null!;
    private EncodingCase _class = null!;
    private EncodingCase _bindings16 = null!;
    private EncodingCase _collection100 = null!;

    [GlobalSetup]
    public void Setup()
    {
        BenchmarkFixture sample = BenchmarkSamples.Require("sample-core");
        _canvas = 1 + (sample.WorkloadSeed("sample-core") & 0xffffUL);
        var text = "Health: 100 / 100 | Shield: 75 / 100 | 玩家状态: Ready";
        var fields = Enumerable.Range(0, 16).Select(i => new UiBindingWrite(new((uint)i + 1), new UiValue.Number(i))).ToArray();
        var rows = Enumerable.Range(0, 100).Select(i => new UiCollectionRecord(new(UiCollectionKeyKind.Integer, i, ""),
            [new(new(1), new UiValue.Text($"Inventory item {i}")), new(new(2), new UiValue.Integer(i))])).ToArray();
        var number = UiPropertyValue.Number(0.75);
        var label = UiPropertyValue.Text(text);
        _number = ControlProperty((uint)UiPropertyId.Value, number);
        _text = ControlProperty((uint)UiPropertyId.Text, label);
        _class = new(UiAbi.UiPresentationCommand.TrySetClass, UiAbi.UiCommandTargetClass.Size, (b, a) =>
        {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetClass.element, new(9, 3));
            b.Text(a, UiAbi.UiCommandTargetClass.@class, "highlighted");
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetClass.enabled, 1u);
        });
        _bindings16 = new(UiAbi.UiPresentationCommand.ApplyBindings, UiAbi.UiCommandBindingUpdates.Size, (b, a) =>
        {
            UiMessageBuilder.U64(a, UiAbi.UiCommandBindingUpdates.document_instance, 987);
            byte[] values = new byte[fields.Length * UiAbi.UiBindingUpdate.Size];
            for (int i = 0; i < fields.Length; i++)
            {
                int at = i * UiAbi.UiBindingUpdate.Size;
                UiMessageBuilder.U32(values, at + UiAbi.UiBindingUpdate.binding, fields[i].Binding.Value);
                b.Value(values, at + UiAbi.UiBindingUpdate.value, fields[i].Value);
            }
            UiMessageBuilder.U32(a, UiAbi.UiCommandBindingUpdates.updates, b.Push(values, UiAbi.UiBindingUpdate.Align));
            UiMessageBuilder.U32(a, UiAbi.UiCommandBindingUpdates.updates + 4, (uint)fields.Length);
        });
        _collection100 = new(UiAbi.UiPresentationCommand.ReplaceCollection, UiAbi.UiCommandCollectionRecords.Size, (b, a) =>
        {
            UiMessageBuilder.U64(a, UiAbi.UiCommandCollectionRecords.document_instance, 987);
            UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionRecords.collection, 1);
            byte[] values = new byte[rows.Length * UiAbi.UiCollectionRecord.Size];
            for (int i = 0; i < rows.Length; i++)
                b.Record(values, i * UiAbi.UiCollectionRecord.Size, rows[i]);
            UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionRecords.records, b.Push(values, UiAbi.UiCollectionRecord.Align));
            UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionRecords.records + 4, (uint)rows.Length);
        });
    }

    // Measure managed message construction, excluding native execution and rendering.
    [Benchmark(Description = "scripting-cs.ui-command.number")]
    public int EncodeNumber() => Encode(_number);

    [Benchmark(Description = "scripting-cs.ui-command.text")]
    public int EncodeText() => Encode(_text);

    [Benchmark(Description = "scripting-cs.ui-command.class")]
    public int EncodeClass() => Encode(_class);

    [Benchmark(Description = "scripting-cs.ui-command.bindings16")]
    public int EncodeBindings16() => Encode(_bindings16);

    [Benchmark(Description = "scripting-cs.ui-command.collection100")]
    public int EncodeCollection100() => Encode(_collection100);

    private int Encode(EncodingCase workload)
    {
        using var builder = new UiMessageBuilder();
        Span<byte> arguments = stackalloc byte[workload.ArgumentBytes];
        arguments.Clear();
        UiMessageBuilder.U64(arguments, 0, _canvas);
        workload.Write(builder, arguments);
        return builder.Finish(workload.Kind, arguments).Length;
    }

    /// <summary>One control property write, which is how a script sets text or a number.</summary>
    private static EncodingCase ControlProperty(uint property, UiPropertyValue value) =>
        new(UiAbi.UiPresentationCommand.WriteControlProperty, UiAbi.UiCommandTargetValue.Size, (b, a) =>
        {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetValue.element, new(9, 3));
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetValue.property, property);
            b.ControlProperty(a, UiAbi.UiCommandTargetValue.value, value);
        });

    private sealed record EncodingCase(
        uint Kind,
        int ArgumentBytes,
        Action<UiMessageBuilder, Span<byte>> Write);
}
