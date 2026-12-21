using System.Text.Json;

namespace Acacia.Editor.Graphs;

public abstract record GraphValue
{
    private GraphValue() { }

    public bool IsReference => this is Asset or Graph or Node or Variable;

    public bool IsNilReference =>
        this switch
        {
            Asset asset => asset.Value.Asset.Value == Guid.Empty,
            Graph graph => graph.Value.IsNil,
            Node node => node.Value.IsNil,
            Variable variable => variable.Value.IsNil,
            _ => false,
        };

    public bool IsFinite =>
        this switch
        {
            F64 value => double.IsFinite(value.Value),
            Vec2 value => double.IsFinite(value.X) && double.IsFinite(value.Y),
            Vec3 value => double.IsFinite(value.X) && double.IsFinite(value.Y) && double.IsFinite(value.Z),
            Vec4 value => double.IsFinite(value.X)
                && double.IsFinite(value.Y)
                && double.IsFinite(value.Z)
                && double.IsFinite(value.W),
            Color value => double.IsFinite(value.R)
                && double.IsFinite(value.G)
                && double.IsFinite(value.B)
                && double.IsFinite(value.A),
            Rect value => double.IsFinite(value.X)
                && double.IsFinite(value.Y)
                && double.IsFinite(value.Width)
                && double.IsFinite(value.Height),
            List list => list.Value.Values.All(item => item.IsFinite),
            Map map => map.Value.Values.Values.All(item => item.IsFinite),
            Opaque opaque => JsonIsFinite(opaque.Value),
            _ => true,
        };

    private static bool JsonIsFinite(JsonElement element)
    {
        switch (element.ValueKind)
        {
            case JsonValueKind.Number:
                return element.TryGetDouble(out var number) && double.IsFinite(number);
            case JsonValueKind.Array:
                foreach (var item in element.EnumerateArray())
                {
                    if (!JsonIsFinite(item))
                    {
                        return false;
                    }
                }

                return true;
            case JsonValueKind.Object:
                foreach (var property in element.EnumerateObject())
                {
                    if (!JsonIsFinite(property.Value))
                    {
                        return false;
                    }
                }

                return true;
            default:
                return true;
        }
    }

    public sealed record Bool(bool Value) : GraphValue;

    public sealed record I64(long Value) : GraphValue;

    public sealed record U64(ulong Value) : GraphValue;

    public sealed record F64(double Value) : GraphValue;

    public sealed record String(string Value) : GraphValue;

    public sealed record Enum(string Value) : GraphValue;

    public sealed record Flags(IReadOnlyList<string> Value) : GraphValue;

    public sealed record Vec2(double X, double Y) : GraphValue;

    public sealed record Vec3(double X, double Y, double Z) : GraphValue;

    public sealed record Vec4(double X, double Y, double Z, double W) : GraphValue;

    public sealed record Color(double R, double G, double B, double A) : GraphValue;

    public sealed record Rect(double X, double Y, double Width, double Height) : GraphValue;

    public sealed record Asset(GraphAssetValue Value) : GraphValue;

    public sealed record Graph(GraphId Value) : GraphValue;

    public sealed record Node(NodeId Value) : GraphValue;

    public sealed record Variable(VariableId Value) : GraphValue;

    public sealed record List(GraphListValue Value) : GraphValue;

    public sealed record Map(GraphMapValue Value) : GraphValue;

    public sealed record Opaque(JsonElement Value) : GraphValue;
}
