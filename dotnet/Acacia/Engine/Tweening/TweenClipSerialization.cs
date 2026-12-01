using System.Numerics;
using System.Text.Json;

namespace Acacia.Engine.Tweening;

internal static class TweenClipSerialization
{
    internal static unsafe TweenClip Read(ReadOnlySpan<byte> data)
    {
        if (data.Length == 0 || data.Length > 16 * 1024 * 1024)
            throw TweenErrors.Create(TweenError.InvalidComposition, "A serialized clip must contain at most 16 MiB.", nameof(data));
        fixed (byte* bytes = data)
            TweenLease.Check(NativeMethods.acacia_tween_clip_validate_definition((IntPtr)bytes, (uint)data.Length));
        // Validation and semantics are shared with Rust. Rebuild the immutable
        // managed description so composition can continue after deserialization.
        using var document = JsonDocument.Parse(data.ToArray());
        var nodes = document.RootElement.GetProperty("nodes").EnumerateArray().ToArray();
        var children = new List<int>?[nodes.Length];
        for (int i = 1; i < nodes.Length; i++)
        {
            int parent = nodes[i].GetProperty("parent").GetInt32();
            (children[parent] ??= []).Add(i);
        }
        var clips = new TweenClip[nodes.Length];
        for (int i = nodes.Length - 1; i >= 0; i--)
        {
            var node = nodes[i];
            var kind = (TweenClip.ContentKind)node.GetProperty("kind").GetByte();
            var settings = ReadSettings(node.GetProperty("settings"));
            var placements = (children[i] ?? []).Select(child =>
                new TweenClip.Placement(nodes[child].GetProperty("at").GetDouble(), clips[child])).ToArray();
            double duration = kind == TweenClip.ContentKind.Sequence
                ? placements.Select(p => p.At + p.Clip.Duration).DefaultIfEmpty().Max()
                : node.GetProperty("duration").GetDouble();
            ValueShape valueShape = default;
            Vector4 toValue = node.TryGetProperty("to", out var to) ? ReadValue(to, out valueShape) : default;
            Vector4? fromValue = node.TryGetProperty("from", out var from) ? ReadValue(from, out _) : null;
            clips[i] = new(kind, duration, settings,
                target: node.TryGetProperty("target", out var target) ? ReadTarget(target) : null,
                valueShape: valueShape,
                from: fromValue,
                to: toValue,
                callbackName: node.TryGetProperty("callback_name", out var callback) ? callback.GetString() : null,
                children: new TweenPlacements(placements),
                joinAt: node.TryGetProperty("join_at", out var join) ? join.GetDouble() : 0,
                effect: node.TryGetProperty("effect", out var effect) ? ReadEffect(effect) : null);
        }
        return clips[0];
    }

    private static Vector4 ReadValue(JsonElement value, out ValueShape shape)
    {
        foreach (var prop in value.EnumerateObject())
        {
            switch (prop.Name)
            {
                case "float":
                    shape = ValueShape.Float;
                    return new(prop.Value.GetSingle(), 0, 0, 0);
                case "vec2":
                    shape = ValueShape.Vec2;
                    return new(prop.Value[0].GetSingle(), prop.Value[1].GetSingle(), 0, 0);
                case "vec3":
                    shape = ValueShape.Vec3;
                    return new(prop.Value[0].GetSingle(), prop.Value[1].GetSingle(), prop.Value[2].GetSingle(), 0);
                case "vec4":
                    shape = ValueShape.Vec4;
                    return new(prop.Value[0].GetSingle(), prop.Value[1].GetSingle(), prop.Value[2].GetSingle(), prop.Value[3].GetSingle());
                case "quat":
                    shape = ValueShape.Quat;
                    return new(prop.Value[0].GetSingle(), prop.Value[1].GetSingle(), prop.Value[2].GetSingle(), prop.Value[3].GetSingle());
                case "color":
                    shape = ValueShape.Color;
                    return new(
                        prop.Value.GetProperty("r").GetSingle(),
                        prop.Value.GetProperty("g").GetSingle(),
                        prop.Value.GetProperty("b").GetSingle(),
                        prop.Value.GetProperty("a").GetSingle());
            }
        }
        throw TweenErrors.Create(TweenError.InvalidValue);
    }

    private static ValueShape ParseShape(string name) => name switch
    {
        "float" => ValueShape.Float,
        "vec2" => ValueShape.Vec2,
        "vec3" => ValueShape.Vec3,
        "vec4" => ValueShape.Vec4,
        "quat" => ValueShape.Quat,
        "color" => ValueShape.Color,
        _ => throw TweenErrors.Create(TweenError.TypeMismatch),
    };

    private static TweenTargetBinding ReadTarget(JsonElement target)
    {
        if (target.TryGetProperty("name", out var name)) return new(default, Name: name.GetString());
        return new(
            default,
            Source: ReadTarget(target.GetProperty("source")),
            SourceShape: ParseShape(target.GetProperty("source_shape").GetString()!),
            Mask: target.GetProperty("mask").GetByte());
    }

    private static TweenEffect ReadEffect(JsonElement value) => new(
        value.GetProperty("kind").GetByte(), value.GetProperty("frequency").GetSingle(),
        value.GetProperty("damping").GetSingle(), value.TryGetProperty("seed", out var seed) ? seed.GetUInt32() : null);

    private static TweenSettings ReadSettings(JsonElement value)
    {
        ulong legs = value.GetProperty("cycles").GetUInt64();
        var mode = (TweenCycleMode)value.GetProperty("cycle_mode").GetByte();
        var repeat = legs == 0 ? TweenRepeat.Forever(mode) : mode switch {
            TweenCycleMode.Yoyo => TweenRepeat.Yoyo(checked((uint)(legs / 2))),
            TweenCycleMode.Rewind => TweenRepeat.Rewind(checked((uint)(legs / 2))),
            TweenCycleMode.Incremental => TweenRepeat.Incremental(checked((uint)legs)),
            _ => TweenRepeat.Restart(checked((uint)legs)),
        };
        var clockJson = value.GetProperty("clock");
        TweenClock clock = clockJson.ValueKind == JsonValueKind.Number
            ? clockJson.GetByte() switch
            {
                0 => TweenClock.Game,
                1 => TweenClock.Real,
                _ => TweenClock.Manual,
            }
            : TweenClock.Named(clockJson.GetString()!);
        return new() {
            Ease = ReadEase(value.GetProperty("ease")), Repeat = repeat,
            Delay = value.GetProperty("delay").GetDouble(), TimeScale = value.GetProperty("time_scale").GetDouble(),
            Clock = clock, UpdatePhase = (TweenUpdatePhase)value.GetProperty("update_phase").GetByte(),
            Conflict = (TweenConflictPolicy)value.GetProperty("conflict").GetByte(),
        };
    }

    private static TweenEase ReadEase(JsonElement value)
    {
        if (value.ValueKind == JsonValueKind.Number) return TweenEase.BuiltIn((Ease)value.GetByte());
        string kind = value.GetProperty("kind").GetString()!;
        return kind switch {
            "built_in" => TweenEase.BuiltIn((Ease)value.GetProperty("ease").GetByte()),
            "in_back" => TweenEase.InBack(value.GetProperty("overshoot").GetSingle()),
            "out_back" => TweenEase.OutBack(value.GetProperty("overshoot").GetSingle()),
            "in_out_back" => TweenEase.InOutBack(value.GetProperty("overshoot").GetSingle()),
            "in_elastic" => TweenEase.InElastic(value.GetProperty("amplitude").GetSingle(), value.GetProperty("period").GetSingle()),
            "out_elastic" => TweenEase.OutElastic(value.GetProperty("amplitude").GetSingle(), value.GetProperty("period").GetSingle()),
            "in_out_elastic" => TweenEase.InOutElastic(value.GetProperty("amplitude").GetSingle(), value.GetProperty("period").GetSingle()),
            _ => ReadCurve(value),
        };
    }

    private static TweenEase ReadCurve(JsonElement value)
    {
        var keys = value.GetProperty("keys").EnumerateArray()
            .Select(key => new TweenCurveKey(key[0].GetSingle(), key[1].GetSingle(), key[2].GetSingle(), key[3].GetSingle())).ToArray();
        using var curve = TweenCurve.Create(keys, (TweenCurveInterpolation)value.GetProperty("interpolation").GetByte());
        return TweenEase.Curve(curve);
    }
}
