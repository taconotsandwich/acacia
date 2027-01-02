using EngineColor = Acacia.Engine.Mathematics.Color;
using NumericsVector2 = System.Numerics.Vector2;
using NumericsVector3 = System.Numerics.Vector3;
using NumericsVector4 = System.Numerics.Vector4;

namespace Acacia.Engine;

public abstract record SettingValue
{
    private SettingValue() { }

    public sealed record Bool(bool Value) : SettingValue;

    public sealed record Int(int Value) : SettingValue;

    public sealed record UInt(uint Value) : SettingValue;

    public sealed record Float(float Value) : SettingValue;

    public sealed record Vector2(NumericsVector2 Value) : SettingValue;

    public sealed record Vector3(NumericsVector3 Value) : SettingValue;

    public sealed record Vector4(NumericsVector4 Value) : SettingValue;

    public sealed record Color(EngineColor Value) : SettingValue;

    public sealed record Enum(int Value) : SettingValue;

    public sealed record AssetReference(AssetId Value) : SettingValue;

    public sealed record NameReference(string Value) : SettingValue;

    internal SettingValueKind Kind =>
        this switch
        {
            Bool => SettingValueKind.Bool,
            Int => SettingValueKind.Int,
            UInt => SettingValueKind.UInt,
            Float => SettingValueKind.Float,
            Vector2 => SettingValueKind.Vector2,
            Vector3 => SettingValueKind.Vector3,
            Vector4 => SettingValueKind.Vector4,
            Color => SettingValueKind.Color,
            Enum => SettingValueKind.Enum,
            AssetReference => SettingValueKind.AssetReference,
            NameReference => SettingValueKind.NameReference,
            _ => throw new InvalidOperationException(),
        };

    internal object WireValue =>
        this switch
        {
            Bool v => v.Value,
            Int v => v.Value,
            UInt v => v.Value,
            Float v => v.Value,
            Vector2 v => new object[] { v.Value.X, v.Value.Y },
            Vector3 v => new object[] { v.Value.X, v.Value.Y, v.Value.Z },
            Vector4 v => new object[] { v.Value.X, v.Value.Y, v.Value.Z, v.Value.W },
            Color v => new Dictionary<string, object>(StringComparer.Ordinal)
            {
                ["r"] = v.Value.R,
                ["g"] = v.Value.G,
                ["b"] = v.Value.B,
                ["a"] = v.Value.A,
            },
            Enum v => v.Value,
            AssetReference v => v.Value.Value.ToString(),
            NameReference v => v.Value,
            _ => throw new InvalidOperationException(),
        };

    internal static SettingValue FromWire(SettingValueKind kind, object value)
    {
        float Number(object v) =>
            v is double or float or long or int
                ? checked((float)Convert.ToDouble(v, System.Globalization.CultureInfo.InvariantCulture))
                : throw new SettingException(SettingErrorCode.InvalidValue, "Numeric field value expected.");
        float[] Vector(int size)
        {
            if (value is not IReadOnlyList<object> values || values.Count != size)
                throw new SettingException(SettingErrorCode.InvalidValue, "Vector length differs from its schema.");
            return values.Select(Number).ToArray();
        }
        EngineColor ParseColor()
        {
            if (
                value is not IReadOnlyDictionary<string, object> table
                || table.Count != 4
                || !table.TryGetValue("r", out object? r)
                || !table.TryGetValue("g", out object? g)
                || !table.TryGetValue("b", out object? b)
                || !table.TryGetValue("a", out object? a)
            )
                throw new SettingException(SettingErrorCode.InvalidValue, "Color value must provide r, g, b, and a.");
            try
            {
                return new EngineColor(Number(r), Number(g), Number(b), Number(a));
            }
            catch (Exception error) when (error is ArgumentOutOfRangeException or OverflowException)
            {
                throw new SettingException(
                    SettingErrorCode.InvalidValue,
                    "Color channels must be finite values within 0..=1."
                );
            }
        }
        return kind switch
        {
            SettingValueKind.Bool when value is bool v => new Bool(v),
            SettingValueKind.Int when value is long v => new Int(checked((int)v)),
            SettingValueKind.UInt when value is long v => new UInt(checked((uint)v)),
            SettingValueKind.Float when value is double or long => new Float(Number(value)),
            SettingValueKind.Vector2 => new Vector2(new NumericsVector2(Vector(2))),
            SettingValueKind.Vector3 => new Vector3(new NumericsVector3(Vector(3))),
            SettingValueKind.Vector4 => new Vector4(new NumericsVector4(Vector(4))),
            SettingValueKind.Color => new Color(ParseColor()),
            SettingValueKind.Enum when value is long v => new Enum(checked((int)v)),
            SettingValueKind.AssetReference when value is string v => new AssetReference(new AssetId(Guid.Parse(v))),
            SettingValueKind.NameReference when value is string v => new NameReference(v),
            _ => throw new SettingException(SettingErrorCode.InvalidValue, "Value kind differs from its schema."),
        };
    }

    internal IEnumerable<double> Components =>
        this switch
        {
            Int v => new double[] { v.Value },
            UInt v => new double[] { v.Value },
            Float v => new double[] { v.Value },
            Enum v => new double[] { v.Value },
            Vector2 v => new double[] { v.Value.X, v.Value.Y },
            Vector3 v => new double[] { v.Value.X, v.Value.Y, v.Value.Z },
            Vector4 v => new double[] { v.Value.X, v.Value.Y, v.Value.Z, v.Value.W },
            Color v => new double[] { v.Value.R, v.Value.G, v.Value.B, v.Value.A },
            _ => Array.Empty<double>(),
        };
}
