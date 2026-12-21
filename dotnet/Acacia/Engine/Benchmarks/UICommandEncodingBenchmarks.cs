using Acacia.Engine.UI;
using BenchmarkDotNet.Attributes;

namespace Acacia.Engine.Benchmarks;

[MemoryDiagnoser]
public class UICommandEncodingBenchmarks
{
    private static readonly Element SampleElement = Element.FromWire((3UL << 32) | 9UL);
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
        var fields = Enumerable
            .Range(0, 16)
            .Select(i => new UIBindingWrite(new((uint)i + 1), new UIValue.Number(i)))
            .ToArray();
        var rows = Enumerable
            .Range(0, 100)
            .Select(i => new UICollectionRecord(
                new(UICollectionKeyKind.Integer, i, ""),
                [new(new(1), new UIValue.Text($"Inventory item {i}")), new(new(2), new UIValue.Integer(i))]
            ))
            .ToArray();
        var number = UIPropertyValue.Number(0.75);
        var label = UIPropertyValue.Text(text);
        _number = ControlProperty((uint)UIPropertyId.Value, number);
        _text = ControlProperty((uint)UIPropertyId.Text, label);
        _class = new(UIAbi.UIPresentationCommand.TrySetClass, UIAbi.UICommandTargetClass.Size, (b, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetClass.element, SampleElement);
            b.Text(a, UIAbi.UICommandTargetClass.@class, "highlighted");
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetClass.enabled, 1u);
        });
        _bindings16 = new(UIAbi.UIPresentationCommand.ApplyBindings, UIAbi.UICommandBindingUpdates.Size, (b, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandBindingUpdates.document_instance, 987);
            byte[] values = new byte[fields.Length * UIAbi.UIBindingUpdate.Size];
            for (int i = 0; i < fields.Length; i++)
            {
                int at = i * UIAbi.UIBindingUpdate.Size;
                UIMessageBuilder.U32(values, at + UIAbi.UIBindingUpdate.binding, fields[i].Binding.Value);
                b.Value(values, at + UIAbi.UIBindingUpdate.value, fields[i].Value);
            }
            UIMessageBuilder.U32(a, UIAbi.UICommandBindingUpdates.updates, b.Push(values, UIAbi.UIBindingUpdate.Align));
            UIMessageBuilder.U32(a, UIAbi.UICommandBindingUpdates.updates + 4, (uint)fields.Length);
        });
        _collection100 = new(
            UIAbi.UIPresentationCommand.ReplaceCollection,
            UIAbi.UICommandCollectionRecords.Size,
            (b, a) =>
            {
                UIMessageBuilder.U64(a, UIAbi.UICommandCollectionRecords.document_instance, 987);
                UIMessageBuilder.U32(a, UIAbi.UICommandCollectionRecords.collection, 1);
                byte[] values = new byte[rows.Length * UIAbi.UICollectionRecord.Size];
                for (int i = 0; i < rows.Length; i++)
                    b.Record(values, i * UIAbi.UICollectionRecord.Size, rows[i]);
                UIMessageBuilder.U32(
                    a,
                    UIAbi.UICommandCollectionRecords.records,
                    b.Push(values, UIAbi.UICollectionRecord.Align)
                );
                UIMessageBuilder.U32(a, UIAbi.UICommandCollectionRecords.records + 4, (uint)rows.Length);
            }
        );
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
        using var builder = new UIMessageBuilder();
        Span<byte> arguments = stackalloc byte[workload.ArgumentBytes];
        arguments.Clear();
        UIMessageBuilder.U64(arguments, 0, _canvas);
        workload.Write(builder, arguments);
        return builder.Finish(workload.Kind, arguments).Length;
    }

    /// <summary>One control property write, which is how a script sets text or a number.</summary>
    private static EncodingCase ControlProperty(uint property, UIPropertyValue value) =>
        new(UIAbi.UIPresentationCommand.WriteControlProperty, UIAbi.UICommandTargetValue.Size, (b, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetValue.element, SampleElement);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetValue.property, property);
            b.ControlProperty(a, UIAbi.UICommandTargetValue.value, value);
        });

    private sealed record EncodingCase(uint Kind, int ArgumentBytes, Action<UIMessageBuilder, Span<byte>> Write);
}
