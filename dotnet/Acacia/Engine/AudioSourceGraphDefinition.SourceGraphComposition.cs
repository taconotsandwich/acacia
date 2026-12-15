using System.Globalization;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public sealed partial class AudioSourceGraphDefinition
{
    /// <summary>Copies this definition with checked defaults for named value inputs.</summary>
    public AudioSourceGraphDefinition WithPreset(IReadOnlyDictionary<string, AudioGraphValue> preset)
    {
        ArgumentNullException.ThrowIfNull(preset);
        var request = AudioSourceGraphNode.Table(("definition", _value), ("preset", PresetValues(preset)));
        return new(Transform(request, false));
    }

    /// <summary>
    /// Inserts independent nodes. Bound inputs read parent output pins; unbound value/trigger
    /// inputs become scope.name. Audio inputs require bindings. Errors leave this definition unchanged.
    /// </summary>
    public AudioGraphComposition Compose(
        string scope,
        AudioSourceGraphDefinition subgraph,
        IReadOnlyDictionary<string, AudioGraphPin>? bindings = null,
        IReadOnlyDictionary<string, AudioGraphValue>? preset = null
    )
    {
        ArgumentNullException.ThrowIfNull(scope);
        ArgumentNullException.ThrowIfNull(subgraph);
        var request = AudioSourceGraphNode.Table(
            ("definition", _value),
            ("subgraph", subgraph._value),
            ("namespace", scope),
            (
                "bindings",
                bindings?.ToDictionary(pair => pair.Key, pair => (object)pair.Value.ToValue(), StringComparer.Ordinal)
                    ?? new Dictionary<string, object>()
            ),
            ("preset", PresetValues(preset))
        );
        var result = Transform(request, true);
        var composition = (IReadOnlyDictionary<string, object>)result["composition"];
        var outputs = ((IReadOnlyDictionary<string, object>)composition["outputs"]).ToDictionary(
            pair => pair.Key,
            pair =>
            {
                var pin = (IReadOnlyDictionary<string, object>)pair.Value;
                return new AudioGraphPin(checked((uint)(long)pin["node"]), (string)pin["pin"]);
            },
            StringComparer.Ordinal
        );
        var inputs = ((IReadOnlyDictionary<string, object>)composition["inputs"]).ToDictionary(
            pair => pair.Key,
            pair => (string)pair.Value,
            StringComparer.Ordinal
        );
        var nodes = ((IReadOnlyDictionary<string, object>)composition["nodes"]).ToDictionary(
            pair => uint.Parse(pair.Key, CultureInfo.InvariantCulture),
            pair => checked((uint)(long)pair.Value)
        );
        var definition = (Dictionary<string, object>)result["definition"];
        _value.Clear();
        foreach (var pair in definition)
            _value.Add(pair.Key, pair.Value);
        return new(outputs, inputs, nodes);
    }

    private static Dictionary<string, object> PresetValues(IReadOnlyDictionary<string, AudioGraphValue>? preset) =>
        preset?.ToDictionary(pair => pair.Key, pair => (object)pair.Value.ToValue(), StringComparer.Ordinal)
        ?? new Dictionary<string, object>();

    private static unsafe Dictionary<string, object> Transform(Dictionary<string, object> request, bool compose)
    {
        var bytes = BinaryValueWriter.EncodeTable(request);
        fixed (byte* data = bytes)
        {
            int count = compose
                ? NativeMethods.acacia_audio_source_graph_compose((IntPtr)data, (uint)bytes.Length, IntPtr.Zero, 0)
                : NativeMethods.acacia_audio_source_graph_preset((IntPtr)data, (uint)bytes.Length, IntPtr.Zero, 0);
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Source graph composition failed"));
            var output = new byte[count];
            fixed (byte* destination = output)
            {
                int written = compose
                    ? NativeMethods.acacia_audio_source_graph_compose(
                        (IntPtr)data,
                        (uint)bytes.Length,
                        (IntPtr)destination,
                        (uint)count
                    )
                    : NativeMethods.acacia_audio_source_graph_preset(
                        (IntPtr)data,
                        (uint)bytes.Length,
                        (IntPtr)destination,
                        (uint)count
                    );
                if (written != count)
                    throw new InvalidOperationException(NativeErrors.Describe("Source graph composition failed"));
            }
            return BinaryValueReader.DecodeTable(output);
        }
    }
}
