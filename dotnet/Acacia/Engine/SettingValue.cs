using System.Numerics;
using EngineColor = Acacia.Engine.Mathematics.Color;

namespace Acacia.Engine;

public abstract record SettingValue
{
    private SettingValue() { }

    public sealed record Bool(bool Value) : SettingValue;

    public sealed record I32(int Value) : SettingValue;

    public sealed record U32(uint Value) : SettingValue;

    public sealed record F32(float Value) : SettingValue;

    public sealed record Vec2(Vector2 Value) : SettingValue;

    public sealed record Vec3(Vector3 Value) : SettingValue;

    public sealed record Vec4(Vector4 Value) : SettingValue;

    public sealed record Color(EngineColor Value) : SettingValue;

    public sealed record Enum(int Value) : SettingValue;

    public sealed record AssetReference(AssetId Value) : SettingValue;

    public sealed record NameReference(string Value) : SettingValue;

    internal SettingValueKind Kind =>
        this switch
        {
            Bool => SettingValueKind.Bool,
            I32 => SettingValueKind.I32,
            U32 => SettingValueKind.U32,
            F32 => SettingValueKind.F32,
            Vec2 => SettingValueKind.Vec2,
            Vec3 => SettingValueKind.Vec3,
            Vec4 => SettingValueKind.Vec4,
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
            I32 v => v.Value,
            U32 v => v.Value,
            F32 v => v.Value,
            Vec2 v => new object[] { v.Value.X, v.Value.Y },
            Vec3 v => new object[] { v.Value.X, v.Value.Y, v.Value.Z },
            Vec4 v => new object[] { v.Value.X, v.Value.Y, v.Value.Z, v.Value.W },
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
                : throw new SettingError(SettingErrorCode.InvalidValue, "Numeric field value expected.");
        float[] Vector(int size)
        {
            if (value is not IReadOnlyList<object> values || values.Count != size)
                throw new SettingError(SettingErrorCode.InvalidValue, "Vector length differs from its schema.");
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
                throw new SettingError(SettingErrorCode.InvalidValue, "Color value must provide r, g, b, and a.");
            try
            {
                return new EngineColor(Number(r), Number(g), Number(b), Number(a));
            }
            catch (Exception error) when (error is ArgumentOutOfRangeException or OverflowException)
            {
                throw new SettingError(
                    SettingErrorCode.InvalidValue,
                    "Color channels must be finite values within 0..=1."
                );
            }
        }
        return kind switch
        {
            SettingValueKind.Bool when value is bool v => new Bool(v),
            SettingValueKind.I32 when value is long v => new I32(checked((int)v)),
            SettingValueKind.U32 when value is long v => new U32(checked((uint)v)),
            SettingValueKind.F32 when value is double or long => new F32(Number(value)),
            SettingValueKind.Vec2 => new Vec2(new Vector2(Vector(2))),
            SettingValueKind.Vec3 => new Vec3(new Vector3(Vector(3))),
            SettingValueKind.Vec4 => new Vec4(new Vector4(Vector(4))),
            SettingValueKind.Color => new Color(ParseColor()),
            SettingValueKind.Enum when value is long v => new Enum(checked((int)v)),
            SettingValueKind.AssetReference when value is string v => new AssetReference(new AssetId(Guid.Parse(v))),
            SettingValueKind.NameReference when value is string v => new NameReference(v),
            _ => throw new SettingError(SettingErrorCode.InvalidValue, "Value kind differs from its schema."),
        };
    }

    internal IEnumerable<double> Components =>
        this switch
        {
            I32 v => new double[] { v.Value },
            U32 v => new double[] { v.Value },
            F32 v => new double[] { v.Value },
            Enum v => new double[] { v.Value },
            Vec2 v => new double[] { v.Value.X, v.Value.Y },
            Vec3 v => new double[] { v.Value.X, v.Value.Y, v.Value.Z },
            Vec4 v => new double[] { v.Value.X, v.Value.Y, v.Value.Z, v.Value.W },
            Color v => new double[] { v.Value.R, v.Value.G, v.Value.B, v.Value.A },
            _ => Array.Empty<double>(),
        };
}
