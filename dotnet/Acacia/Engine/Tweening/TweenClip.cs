using System.Numerics;

namespace Acacia.Engine.Tweening;

/// <summary>An immutable, reusable description. Nothing runs before Play.</summary>
public sealed class TweenClip
{
    private TweenPreparedClip? _prepared;
    internal TweenPreparedClip Prepared
    {
        get
        {
            var existing = Volatile.Read(ref _prepared);
            if (existing is not null)
                return existing;
            var candidate = new TweenPreparedClip(this);
            existing = Interlocked.CompareExchange(ref _prepared, candidate, null);
            if (existing is null)
                return candidate;
            candidate.Dispose();
            return existing;
        }
    }

    internal enum ContentKind : byte
    {
        To,
        Delay,
        Callback,
        Sequence,
    }

    internal readonly record struct Placement(double At, TweenClip Clip);

    internal ContentKind Kind { get; }
    internal TweenTargetBinding? Target { get; }
    internal ValueShape ValueShape { get; }
    internal Vector4? From { get; }
    internal Vector4 ToValue { get; }
    internal TweenEffect? Effect { get; }
    internal Action? CallbackAction { get; }
    internal string? CallbackName { get; }
    private readonly TweenPlacements _children;
    internal Placement[] Children => _children.Items;
    internal double ContentDuration { get; }
    internal double JoinAt { get; }

    public TweenSettings Settings { get; }
    public double Duration => Settings.TotalDuration(ContentDuration);

    internal TweenClip(
        ContentKind kind,
        double duration,
        TweenSettings settings,
        TweenTargetBinding? target = null,
        ValueShape valueShape = default,
        Vector4? from = null,
        Vector4 to = default,
        Action? callback = null,
        string? callbackName = null,
        TweenPlacements? children = null,
        double joinAt = 0,
        TweenEffect? effect = null
    )
    {
        Kind = kind;
        ContentDuration = duration;
        Settings = settings;
        Target = target;
        ValueShape = valueShape;
        From = from;
        ToValue = to;
        CallbackAction = callback;
        CallbackName = callbackName;
        _children = children ?? TweenPlacements.Empty;
        JoinAt = joinAt;
        Effect = effect;
    }

    public TweenHandle Play() => TweenClipBridge.Play(this, TweenBindings.Empty);

    internal byte[] Serialize() => TweenClipBridge.Encode(this, null, null).WrittenSpan.ToArray();

    internal static TweenClip Deserialize(ReadOnlySpan<byte> data) => TweenClipSerialization.Read(data);

    public TweenHandle Play(TweenBindings bindings)
    {
        ArgumentNullException.ThrowIfNull(bindings);
        return TweenClipBridge.Play(this, bindings);
    }

    public static TweenClip To<T>(TweenTarget<T> target, T to, double duration, TweenSettings? settings = null)
        where T : unmanaged => Animation(target, null, to, duration, settings ?? TweenSettings.Default);

    public static TweenClip FromTo<T>(
        TweenTarget<T> target,
        T from,
        T to,
        double duration,
        TweenSettings? settings = null
    )
        where T : unmanaged =>
        Animation(target, TweenTypedValue<T>.Pack(from), to, duration, settings ?? TweenSettings.Default);

    private static TweenClip Animation<T>(
        TweenTarget<T> target,
        Vector4? from,
        T to,
        double duration,
        TweenSettings settings
    )
        where T : unmanaged
    {
        if (target.Binding is null)
            throw TweenErrors.Create(TweenError.MissingBinding, "A target is required.", nameof(target));
        TweenSettings.RequireTime(duration, nameof(duration));
        settings.Validate(duration);
        return new(
            ContentKind.To,
            duration,
            settings,
            target.Binding,
            TweenTypedValue<T>.Shape,
            from,
            TweenTypedValue<T>.Pack(to)
        );
    }

    public static TweenClip Delay(double duration)
    {
        TweenSettings.RequireTime(duration, nameof(duration));
        return new(ContentKind.Delay, duration, TweenSettings.Default);
    }

    internal static TweenClip CreateEffect<T>(TweenTarget<T> target, T amplitude, double duration, TweenEffect effect)
        where T : unmanaged
    {
        effect.Validate<T>(duration);
        if (target.Binding is null)
            throw TweenErrors.Create(TweenError.MissingBinding, "A target is required.", nameof(target));
        return new(
            ContentKind.To,
            duration,
            TweenSettings.Default,
            target.Binding,
            TweenTypedValue<T>.Shape,
            to: TweenTypedValue<T>.Pack(amplitude),
            effect: effect
        );
    }

    public static TweenClip Callback(Action callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        return new(ContentKind.Callback, 0, TweenSettings.Default, callback: callback);
    }

    public static TweenClip Callback(string name)
    {
        TweenErrors.RequireName(name);
        return new(ContentKind.Callback, 0, TweenSettings.Default, callbackName: name);
    }

    public static TweenClip Sequence() => new(ContentKind.Sequence, 0, TweenSettings.Default);

    public TweenClip With(TweenSettings settings)
    {
        ArgumentNullException.ThrowIfNull(settings);
        settings.Validate(ContentDuration);
        return new(
            Kind,
            ContentDuration,
            settings,
            Target,
            ValueShape,
            From,
            ToValue,
            CallbackAction,
            CallbackName,
            _children,
            JoinAt,
            Effect
        );
    }

    public TweenClip Append(TweenClip child)
    {
        var sequence = AsSequence();
        return sequence.Place(sequence.ContentDuration, child, true);
    }

    public TweenClip Join(TweenClip child)
    {
        var sequence = AsSequence();
        return sequence.Place(sequence.JoinAt, child, false);
    }

    public TweenClip Insert(double atSeconds, TweenClip child) => AsSequence().Place(atSeconds, child, false);

    private TweenClip AsSequence() =>
        Kind == ContentKind.Sequence
            ? this
            : new(ContentKind.Sequence, Duration, TweenSettings.Default, children: new([new(0, this)]));

    private TweenClip Place(double at, TweenClip child, bool append)
    {
        ArgumentNullException.ThrowIfNull(child);
        TweenSettings.RequireTime(at, nameof(at));
        double end = at + child.Duration;
        if (double.IsFinite(child.Duration) && !double.IsFinite(end))
            throw TweenErrors.Create(TweenError.InvalidTime, nameof(at), "The placement duration overflows.");
        Settings.Validate(Math.Max(ContentDuration, end));
        return new(
            ContentKind.Sequence,
            Math.Max(ContentDuration, end),
            Settings,
            children: _children.Append(new(at, child)),
            joinAt: append ? at : JoinAt
        );
    }
}
