using System.Text;
using Acacia.Engine.UI;
using BenchmarkDotNet.Attributes;

namespace Acacia.Engine.Benchmarks;

[MemoryDiagnoser]
public class UICommandEncodingBenchmarks
{
    private UIValue _number = null!;
    private UIValue _text = null!;
    private string _className = null!;
    private UIBindingWrite[] _bindings16 = null!;
    private UICollectionRecord[] _collection100 = null!;

    [GlobalSetup]
    public void Setup()
    {
        BenchmarkFixture sample = BenchmarkSamples.Require("sample-core");
        ulong sampleSeed = sample.WorkloadSeed("sample-core");
        uint bindingBase = checked((uint)(1 + (sampleSeed & 0xffUL)));
        long rowBase = (long)(sampleSeed & 0xffffUL);
        _number = new UIValue.Number(0.75 + (sampleSeed & 0xfUL) * 0.01);
        _text = new UIValue.Text($"Health: 100 / 100 | Shield: 75 / 100 | 玩家状态: Ready ({sampleSeed & 0xffUL})");
        _className = $"highlighted-{sampleSeed & 0xfUL}";
        _bindings16 = Enumerable
            .Range(0, 16)
            .Select(i => new UIBindingWrite(new(bindingBase + (uint)i), new UIValue.Number(i)))
            .ToArray();
        _collection100 = Enumerable
            .Range(0, 100)
            .Select(i => new UICollectionRecord(
                new(UICollectionKeyKind.Integer, rowBase + i, ""),
                [new(new(1), new UIValue.Text($"Inventory item {i}")), new(new(2), new UIValue.Integer(rowBase + i))]
            ))
            .ToArray();
    }

    // Measure managed payload encoding, excluding native execution and rendering.
    [Benchmark(Description = "scripting-cs.ui-command.number")]
    public int EncodeNumber() => UIValueCodec.EncodeValue(_number).Length;

    [Benchmark(Description = "scripting-cs.ui-command.text")]
    public int EncodeText() => UIValueCodec.EncodeValue(_text).Length;

    [Benchmark(Description = "scripting-cs.ui-command.class")]
    public int EncodeClass() => Encoding.UTF8.GetBytes(_className).Length;

    [Benchmark(Description = "scripting-cs.ui-command.bindings16")]
    public int EncodeBindings16() => UIValueCodec.EncodeBindingWrites(_bindings16).Length;

    [Benchmark(Description = "scripting-cs.ui-command.collection100")]
    public int EncodeCollection100() => UIValueCodec.EncodeCollectionRecords(_collection100).Length;
}
