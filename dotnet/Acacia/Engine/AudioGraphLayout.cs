using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public readonly record struct AudioGraphNodePin(string Name, AudioGraphSignal Signal, bool Required);
public readonly record struct AudioGraphInterfacePin(string Name, AudioGraphSignal Signal, AudioGraphPin Source);
public sealed record AudioGraphNodeLayout(uint Id, IReadOnlyList<AudioGraphNodePin> Inputs, IReadOnlyList<AudioGraphNodePin> Outputs);
public sealed record AudioGraphLayout(
    IReadOnlyList<uint> ExecutionOrder,
    IReadOnlyList<AudioGraphInterfacePin> Inputs,
    IReadOnlyList<AudioGraphInterfacePin> Outputs,
    IReadOnlyList<AudioGraphNodeLayout> Nodes,
    int DelaySamples)
{
    internal static AudioGraphLayout Read(byte[] bytes)
    {
        var value = BinaryValueReader.DecodeTable(bytes);
        var order = ((IReadOnlyList<object>)value["execution_order"]).Select(item => checked((uint)(long)item)).ToArray();
        var inputs = Array(value, "inputs", Interface);
        var outputs = Array(value, "outputs", Interface);
        var nodes = Array(value, "nodes", node => new AudioGraphNodeLayout(
            checked((uint)(long)node["id"]), Array(node, "inputs", Pin), Array(node, "outputs", Pin)));
        return new(order, inputs, outputs, nodes, checked((int)(long)value["delay_samples"]));
    }

    private static T[] Array<T>(IReadOnlyDictionary<string, object> value, string key, Func<IReadOnlyDictionary<string, object>, T> read) =>
        ((IReadOnlyList<object>)value[key]).Select(item => read((IReadOnlyDictionary<string, object>)item)).ToArray();
    private static AudioGraphNodePin Pin(IReadOnlyDictionary<string, object> value) =>
        new((string)value["name"], Signal(value["signal"]), (bool)value["required"]);
    private static AudioGraphInterfacePin Interface(IReadOnlyDictionary<string, object> value)
    {
        var source = (IReadOnlyDictionary<string, object>)value["source"];
        return new((string)value["name"], Signal(value["signal"]), new(checked((uint)(long)source["node"]), (string)source["pin"]));
    }
    private static AudioGraphSignal Signal(object value)
    {
        var signal = (IReadOnlyDictionary<string, object>)value;
        return (string)signal["type"] switch {
            "float" => AudioGraphSignal.Float,
            "integer" => AudioGraphSignal.Integer,
            "boolean" => AudioGraphSignal.Boolean,
            "trigger" => AudioGraphSignal.Trigger,
            "audio" => AudioGraphSignal.Audio(checked((ushort)(long)signal["channels"])),
            _ => throw new InvalidOperationException("Native graph layout contains an unknown signal type."),
        };
    }
}
