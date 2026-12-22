#nullable enable
using System.Text.Json;

namespace Acacia.Engine.Curves;

/// <summary>
/// Canonical easing curve shared by scripts, tweening, timelines, cameras, animation blends, and UI.
/// </summary>
public readonly struct Ease : IEquatable<Ease>
{
    private const uint TagLinear = 0;
    private const uint TagInSine = 1;
    private const uint TagOutSine = 2;
    private const uint TagInOutSine = 3;
    private const uint TagInQuad = 4;
    private const uint TagOutQuad = 5;
    internal const uint TagInOutQuad = 6;
    private const uint TagInCubic = 7;
    private const uint TagOutCubic = 8;
    private const uint TagInOutCubic = 9;
    private const uint TagInQuart = 10;
    private const uint TagOutQuart = 11;
    private const uint TagInOutQuart = 12;
    private const uint TagInQuint = 13;
    private const uint TagOutQuint = 14;
    private const uint TagInOutQuint = 15;
    private const uint TagInExpo = 16;
    private const uint TagOutExpo = 17;
    private const uint TagInOutExpo = 18;
    private const uint TagInCirc = 19;
    private const uint TagOutCirc = 20;
    private const uint TagInOutCirc = 21;
    private const uint TagInBack = 22;
    private const uint TagOutBack = 23;
    private const uint TagInOutBack = 24;
    private const uint TagInElastic = 25;
    private const uint TagOutElastic = 26;
    private const uint TagInOutElastic = 27;
    private const uint TagInBounce = 28;
    private const uint TagOutBounce = 29;
    private const uint TagInOutBounce = 30;
    private const uint TagSpring = 31;
    private const uint TagBack = 32;
    private const uint TagElastic = 33;
    private const uint TagCubicBezier = 34;
    private const uint TagSteps = 35;

    public const int BuiltInCount = 32;

    internal readonly FfiEase Wire;

    internal Ease(FfiEase wire) => Wire = wire;

    private static Ease BuiltIn(uint tag) => new(new FfiEase { Tag = tag });

    public static Ease Linear => default;
    public static Ease InSine => BuiltIn(TagInSine);
    public static Ease OutSine => BuiltIn(TagOutSine);
    public static Ease InOutSine => BuiltIn(TagInOutSine);
    public static Ease InQuad => BuiltIn(TagInQuad);
    public static Ease OutQuad => BuiltIn(TagOutQuad);
    public static Ease InOutQuad => BuiltIn(TagInOutQuad);
    public static Ease InCubic => BuiltIn(TagInCubic);
    public static Ease OutCubic => BuiltIn(TagOutCubic);
    public static Ease InOutCubic => BuiltIn(TagInOutCubic);
    public static Ease InQuart => BuiltIn(TagInQuart);
    public static Ease OutQuart => BuiltIn(TagOutQuart);
    public static Ease InOutQuart => BuiltIn(TagInOutQuart);
    public static Ease InQuint => BuiltIn(TagInQuint);
    public static Ease OutQuint => BuiltIn(TagOutQuint);
    public static Ease InOutQuint => BuiltIn(TagInOutQuint);
    public static Ease InExpo => BuiltIn(TagInExpo);
    public static Ease OutExpo => BuiltIn(TagOutExpo);
    public static Ease InOutExpo => BuiltIn(TagInOutExpo);
    public static Ease InCirc => BuiltIn(TagInCirc);
    public static Ease OutCirc => BuiltIn(TagOutCirc);
    public static Ease InOutCirc => BuiltIn(TagInOutCirc);
    public static Ease InBack => BuiltIn(TagInBack);
    public static Ease OutBack => BuiltIn(TagOutBack);
    public static Ease InOutBack => BuiltIn(TagInOutBack);
    public static Ease InElastic => BuiltIn(TagInElastic);
    public static Ease OutElastic => BuiltIn(TagOutElastic);
    public static Ease InOutElastic => BuiltIn(TagInOutElastic);
    public static Ease InBounce => BuiltIn(TagInBounce);
    public static Ease OutBounce => BuiltIn(TagOutBounce);
    public static Ease InOutBounce => BuiltIn(TagInOutBounce);
    public static Ease Spring => BuiltIn(TagSpring);

    /// <summary>CSS <c>ease</c> keyword preset: <c>cubic-bezier(0.25, 0.1, 0.25, 1.0)</c>.</summary>
    public static Ease CssEase => CubicBezier(0.25f, 0.1f, 0.25f, 1.0f);

    /// <summary>CSS <c>ease-in</c> keyword preset: <c>cubic-bezier(0.42, 0.0, 1.0, 1.0)</c>.</summary>
    public static Ease EaseIn => CubicBezier(0.42f, 0.0f, 1.0f, 1.0f);

    /// <summary>CSS <c>ease-out</c> keyword preset: <c>cubic-bezier(0.0, 0.0, 0.58, 1.0)</c>.</summary>
    public static Ease EaseOut => CubicBezier(0.0f, 0.0f, 0.58f, 1.0f);

    /// <summary>CSS <c>ease-in-out</c> keyword preset: <c>cubic-bezier(0.42, 0.0, 0.58, 1.0)</c>.</summary>
    public static Ease EaseInOut => CubicBezier(0.42f, 0.0f, 0.58f, 1.0f);

    /// <summary>Hermite smoothstep <c>t*t*(3-2*t)</c> as <c>cubic-bezier(1/3, 0, 2/3, 1)</c>.</summary>
    public static Ease SmoothStep => CubicBezier(1.0f / 3.0f, 0.0f, 2.0f / 3.0f, 1.0f);

    private static readonly Ease[] BuiltInAllArray = Enumerable
        .Range(0, BuiltInCount)
        .Select(i => BuiltIn((uint)i))
        .ToArray();

    /// <summary>All 32 built-in variants in canonical tag order (<c>0..31</c>).</summary>
    public static IReadOnlyList<Ease> BuiltInAll => BuiltInAllArray;

    public static Ease Back(EaseDirection direction, float overshoot)
    {
        EnumGuards.ThrowIfUndefined(direction, nameof(direction));
        if (!float.IsFinite(overshoot) || overshoot < 0f)
            throw new ArgumentOutOfRangeException(
                nameof(overshoot),
                overshoot,
                "Overshoot must be finite and non-negative."
            );
        return new(
            new FfiEase
            {
                Tag = TagBack,
                A = (uint)direction,
                B = FloatBits(overshoot),
            }
        );
    }

    public static Ease Elastic(EaseDirection direction, float amplitude, float period)
    {
        EnumGuards.ThrowIfUndefined(direction, nameof(direction));
        if (!float.IsFinite(amplitude) || amplitude <= 0f)
            throw new ArgumentOutOfRangeException(
                nameof(amplitude),
                amplitude,
                "Amplitude must be finite and positive."
            );
        if (!float.IsFinite(period) || period <= 0f)
            throw new ArgumentOutOfRangeException(nameof(period), period, "Period must be finite and positive.");
        return new(
            new FfiEase
            {
                Tag = TagElastic,
                A = (uint)direction,
                B = FloatBits(amplitude),
                C = FloatBits(period),
            }
        );
    }

    public static Ease CubicBezier(float x1, float y1, float x2, float y2)
    {
        if (!float.IsFinite(x1) || x1 < 0f || x1 > 1f)
            throw new ArgumentOutOfRangeException(nameof(x1), x1, "Bezier x1 coordinate must lie in [0, 1].");
        if (!float.IsFinite(y1))
            throw new ArgumentOutOfRangeException(nameof(y1), y1, "Bezier y1 coordinate must be finite.");
        if (!float.IsFinite(x2) || x2 < 0f || x2 > 1f)
            throw new ArgumentOutOfRangeException(nameof(x2), x2, "Bezier x2 coordinate must lie in [0, 1].");
        if (!float.IsFinite(y2))
            throw new ArgumentOutOfRangeException(nameof(y2), y2, "Bezier y2 coordinate must be finite.");
        return new(
            new FfiEase
            {
                Tag = TagCubicBezier,
                A = FloatBits(x1),
                B = FloatBits(y1),
                C = FloatBits(x2),
                D = FloatBits(y2),
            }
        );
    }

    public static Ease Steps(uint count, StepPosition position = StepPosition.JumpEnd)
    {
        EnumGuards.ThrowIfUndefined(position, nameof(position));
        if (count == 0 || (position == StepPosition.JumpNone && count < 2))
            throw new ArgumentOutOfRangeException(
                nameof(count),
                count,
                "Step count must be >= 1 (or >= 2 for JumpNone)."
            );
        return new(
            new FfiEase
            {
                Tag = TagSteps,
                A = count,
                B = (uint)position,
            }
        );
    }

    public static Ease FromBuiltInIndex(byte index)
    {
        if (index >= BuiltInCount)
            throw new ArgumentOutOfRangeException(nameof(index), index, "Unknown built-in Ease index.");
        return BuiltIn(index);
    }

    /// <summary>This ease's index in <see cref="BuiltInAll"/>, or <c>null</c> for a parameterized ease.</summary>
    public byte? BuiltInIndex =>
        Wire.Tag <= TagSpring && Wire.A == 0 && Wire.B == 0 && Wire.C == 0 && Wire.D == 0 ? (byte)Wire.Tag : null;

    /// <summary>Whether this ease's parameters are valid.</summary>
    public bool IsValid => NativeMethods.acacia_curve_ease_validate(Wire) == StatusCode.Ok;

    /// <summary>Return this ease, or throw when its parameters are invalid.</summary>
    public Ease Validate() => IsValid ? this : throw new ArgumentException("Invalid Ease parameters.");

    /// <summary>Evaluate this easing curve through the engine's canonical native evaluator.</summary>
    public float Evaluate(float normalizedTime)
    {
        if (!float.IsFinite(normalizedTime))
            throw new ArgumentOutOfRangeException(
                nameof(normalizedTime),
                normalizedTime,
                "Normalized time must be finite."
            );
        StatusCode status = EvaluateNative(normalizedTime, out float result);
        if (status == StatusCode.InvalidArgument)
            throw new ArgumentOutOfRangeException(
                nameof(normalizedTime),
                "Invalid Ease parameters or non-finite time."
            );
        if (status != StatusCode.Ok)
            throw new InvalidOperationException($"Native ease evaluation failed with status {status}.");
        return result;
    }

    /// <summary>Evaluate at <paramref name="normalizedTime"/>, or return false for invalid parameters
    /// or a non-finite time.</summary>
    public bool TryEvaluate(float normalizedTime, out float value)
    {
        bool evaluated = EvaluateNative(normalizedTime, out value) == StatusCode.Ok;
        if (!evaluated)
            value = 0f;
        return evaluated;
    }

    private unsafe StatusCode EvaluateNative(float normalizedTime, out float value)
    {
        float result = 0f;
        StatusCode status = NativeMethods.acacia_curve_ease_evaluate(Wire, normalizedTime, (IntPtr)(&result));
        value = result;
        return status;
    }

    public static bool TryFromName(string? name, out Ease ease)
    {
        switch (name)
        {
            case "Linear" or "linear":
                ease = Linear;
                return true;
            case "ease":
                ease = CssEase;
                return true;
            case "ease-in":
                ease = EaseIn;
                return true;
            case "ease-out":
                ease = EaseOut;
                return true;
            case "ease-in-out":
                ease = EaseInOut;
                return true;
            case "InSine" or "in_sine":
                ease = InSine;
                return true;
            case "OutSine" or "out_sine":
                ease = OutSine;
                return true;
            case "InOutSine" or "in_out_sine":
                ease = InOutSine;
                return true;
            case "InQuad" or "in_quad":
                ease = InQuad;
                return true;
            case "OutQuad" or "out_quad":
                ease = OutQuad;
                return true;
            case "InOutQuad" or "in_out_quad":
                ease = InOutQuad;
                return true;
            case "InCubic" or "in_cubic":
                ease = InCubic;
                return true;
            case "OutCubic" or "out_cubic":
                ease = OutCubic;
                return true;
            case "InOutCubic" or "in_out_cubic":
                ease = InOutCubic;
                return true;
            case "InQuart" or "in_quart":
                ease = InQuart;
                return true;
            case "OutQuart" or "out_quart":
                ease = OutQuart;
                return true;
            case "InOutQuart" or "in_out_quart":
                ease = InOutQuart;
                return true;
            case "InQuint" or "in_quint":
                ease = InQuint;
                return true;
            case "OutQuint" or "out_quint":
                ease = OutQuint;
                return true;
            case "InOutQuint" or "in_out_quint":
                ease = InOutQuint;
                return true;
            case "InExpo" or "in_expo":
                ease = InExpo;
                return true;
            case "OutExpo" or "out_expo":
                ease = OutExpo;
                return true;
            case "InOutExpo" or "in_out_expo":
                ease = InOutExpo;
                return true;
            case "InCirc" or "in_circ":
                ease = InCirc;
                return true;
            case "OutCirc" or "out_circ":
                ease = OutCirc;
                return true;
            case "InOutCirc" or "in_out_circ":
                ease = InOutCirc;
                return true;
            case "InBack" or "in_back":
                ease = InBack;
                return true;
            case "OutBack" or "out_back":
                ease = OutBack;
                return true;
            case "InOutBack" or "in_out_back":
                ease = InOutBack;
                return true;
            case "InElastic" or "in_elastic":
                ease = InElastic;
                return true;
            case "OutElastic" or "out_elastic":
                ease = OutElastic;
                return true;
            case "InOutElastic" or "in_out_elastic":
                ease = InOutElastic;
                return true;
            case "InBounce" or "in_bounce":
                ease = InBounce;
                return true;
            case "OutBounce" or "out_bounce":
                ease = OutBounce;
                return true;
            case "InOutBounce" or "in_out_bounce":
                ease = InOutBounce;
                return true;
            case "Spring" or "spring":
                ease = Spring;
                return true;
            default:
                ease = default;
                return false;
        }
    }

    private static uint FloatBits(float value) => BitConverter.SingleToUInt32Bits(value == 0f ? 0f : value);

    public bool Equals(Ease other) =>
        Wire.Tag == other.Wire.Tag
        && Wire.A == other.Wire.A
        && Wire.B == other.Wire.B
        && Wire.C == other.Wire.C
        && Wire.D == other.Wire.D;

    public override bool Equals(object? obj) => obj is Ease other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Wire.Tag, Wire.A, Wire.B, Wire.C, Wire.D);

    public static bool operator ==(Ease left, Ease right) => left.Equals(right);

    public static bool operator !=(Ease left, Ease right) => !left.Equals(right);

    public override string ToString() =>
        BuiltInName
        ?? Wire.Tag switch
        {
            TagBack => $"Back({(EaseDirection)Wire.A}, {BitConverter.UInt32BitsToSingle(Wire.B)})",
            TagElastic => $"Elastic({(EaseDirection)Wire.A}, {BitConverter.UInt32BitsToSingle(Wire.B)}, "
                + $"{BitConverter.UInt32BitsToSingle(Wire.C)})",
            TagCubicBezier =>
                $"CubicBezier({BitConverter.UInt32BitsToSingle(Wire.A)}, {BitConverter.UInt32BitsToSingle(Wire.B)}, "
                    + $"{BitConverter.UInt32BitsToSingle(Wire.C)}, {BitConverter.UInt32BitsToSingle(Wire.D)})",
            TagSteps => $"Steps({Wire.A}, {(StepPosition)Wire.B})",
            _ => $"Ease({Wire.Tag})",
        };

    /// <summary>The name of a built-in ease (<c>InOutQuad</c>), or <c>null</c> for a parameterized one.</summary>
    public string? BuiltInName =>
        Wire.Tag switch
        {
            TagLinear => nameof(Linear),
            TagInSine => nameof(InSine),
            TagOutSine => nameof(OutSine),
            TagInOutSine => nameof(InOutSine),
            TagInQuad => nameof(InQuad),
            TagOutQuad => nameof(OutQuad),
            TagInOutQuad => nameof(InOutQuad),
            TagInCubic => nameof(InCubic),
            TagOutCubic => nameof(OutCubic),
            TagInOutCubic => nameof(InOutCubic),
            TagInQuart => nameof(InQuart),
            TagOutQuart => nameof(OutQuart),
            TagInOutQuart => nameof(InOutQuart),
            TagInQuint => nameof(InQuint),
            TagOutQuint => nameof(OutQuint),
            TagInOutQuint => nameof(InOutQuint),
            TagInExpo => nameof(InExpo),
            TagOutExpo => nameof(OutExpo),
            TagInOutExpo => nameof(InOutExpo),
            TagInCirc => nameof(InCirc),
            TagOutCirc => nameof(OutCirc),
            TagInOutCirc => nameof(InOutCirc),
            TagInBack => nameof(InBack),
            TagOutBack => nameof(OutBack),
            TagInOutBack => nameof(InOutBack),
            TagInElastic => nameof(InElastic),
            TagOutElastic => nameof(OutElastic),
            TagInOutElastic => nameof(InOutElastic),
            TagInBounce => nameof(InBounce),
            TagOutBounce => nameof(OutBounce),
            TagInOutBounce => nameof(InOutBounce),
            TagSpring => nameof(Spring),
            _ => null,
        };

    internal void WriteJson(Utf8JsonWriter writer)
    {
        if (BuiltInName is { } name)
        {
            writer.WriteStringValue(name);
            return;
        }
        writer.WriteStartObject();
        switch (Wire.Tag)
        {
            case TagBack:
                writer.WriteStartObject("Back");
                writer.WriteString("direction", Enum.GetName((EaseDirection)Wire.A) ?? "Out");
                writer.WriteNumber("overshoot", BitConverter.UInt32BitsToSingle(Wire.B));
                writer.WriteEndObject();
                break;
            case TagElastic:
                writer.WriteStartObject("Elastic");
                writer.WriteString("direction", Enum.GetName((EaseDirection)Wire.A) ?? "InOut");
                writer.WriteNumber("amplitude", BitConverter.UInt32BitsToSingle(Wire.B));
                writer.WriteNumber("period", BitConverter.UInt32BitsToSingle(Wire.C));
                writer.WriteEndObject();
                break;
            case TagCubicBezier:
                writer.WriteStartObject("CubicBezier");
                writer.WriteNumber("x1", BitConverter.UInt32BitsToSingle(Wire.A));
                writer.WriteNumber("y1", BitConverter.UInt32BitsToSingle(Wire.B));
                writer.WriteNumber("x2", BitConverter.UInt32BitsToSingle(Wire.C));
                writer.WriteNumber("y2", BitConverter.UInt32BitsToSingle(Wire.D));
                writer.WriteEndObject();
                break;
            case TagSteps:
                writer.WriteStartObject("Steps");
                writer.WriteNumber("count", Wire.A);
                writer.WriteString("position", Enum.GetName((StepPosition)Wire.B) ?? "JumpEnd");
                writer.WriteEndObject();
                break;
            default:
                throw new InvalidOperationException($"Invalid ease wire tag {Wire.Tag}.");
        }
        writer.WriteEndObject();
    }

    internal static Ease ReadJson(JsonElement element)
    {
        if (element.ValueKind == JsonValueKind.String)
        {
            if (TryFromName(element.GetString(), out Ease named))
                return named;
            throw new FormatException($"Unknown ease name '{element.GetString()}'.");
        }
        if (element.TryGetProperty("Back", out JsonElement back))
        {
            return Back(
                Enum.Parse<EaseDirection>(back.GetProperty("direction").GetString()!),
                back.GetProperty("overshoot").GetSingle()
            );
        }
        if (element.TryGetProperty("Elastic", out JsonElement elastic))
        {
            return Elastic(
                Enum.Parse<EaseDirection>(elastic.GetProperty("direction").GetString()!),
                elastic.GetProperty("amplitude").GetSingle(),
                elastic.GetProperty("period").GetSingle()
            );
        }
        if (element.TryGetProperty("CubicBezier", out JsonElement bezier))
        {
            return CubicBezier(
                bezier.GetProperty("x1").GetSingle(),
                bezier.GetProperty("y1").GetSingle(),
                bezier.GetProperty("x2").GetSingle(),
                bezier.GetProperty("y2").GetSingle()
            );
        }
        if (element.TryGetProperty("Steps", out JsonElement steps))
        {
            return Steps(
                steps.GetProperty("count").GetUInt32(),
                Enum.Parse<StepPosition>(steps.GetProperty("position").GetString()!)
            );
        }
        throw new FormatException("Unknown ease JSON object.");
    }
}
