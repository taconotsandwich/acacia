using System.ComponentModel;

namespace Acacia.Engine;

/// <summary>Builds a generated map frame from one step's samples and passes it to <paramref name="handler"/>.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public delegate void InputStepInvoker<THandler>(THandler handler, in InputStepSamples samples)
    where THandler : Delegate;

/// <summary>
/// The subscriptions behind the generated per-map <c>FixedStep</c> events.
/// Each handler gets its own native reader, so handlers never take input
/// from each other, and runs once per fixed step, before <c>IFixedUpdate</c>,
/// with everything since its own previous step.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class InputFixedStep
{
    /// <summary>Subscribes <paramref name="handler"/> to the fixed steps of <paramref name="user"/>'s map.</summary>
    public static void Add<THandler>(
        InputUser user,
        ulong mapId,
        string mapName,
        THandler? handler,
        InputStepInvoker<THandler> invoker)
        where THandler : Delegate
    {
        ArgumentNullException.ThrowIfNull(handler);
        ArgumentNullException.ThrowIfNull(invoker);
        int index = user.Index;
        if (index < 0)
            throw new InvalidOperationException("Input user is default; take users from Input.");
        ulong reader = NativeMethods.acacia_input_fixed_reader_create(index, mapId);
        if (reader == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe($"Input map '{mapName}' has no fixed-step reader for {user}"));
        InputSession.Current.Handlers.AddStep(
            new InputStepHandler<THandler>(handler, invoker, index, mapId, new InputCursor(reader)));
    }

    /// <summary>Removes the last subscription of <paramref name="handler"/>; a default user or a null handler is a no-op, as for any event.</summary>
    public static void Remove<THandler>(InputUser user, ulong mapId, THandler? handler)
        where THandler : Delegate
    {
        int index = user.Index;
        if (handler is null || index < 0)
            return;
        InputSession.Current.Handlers.RemoveStep(index, mapId, handler);
    }

    /// <summary>Runs every fixed-step handler once; the native fixed schedule calls it on each step.</summary>
    internal static void Dispatch() => InputSession.Current.Handlers.DispatchSteps();
}

/// <summary>One fixed-step subscription: its user, its map and its own cursor.</summary>
internal abstract class InputStepHandler : InputHandler
{
    private readonly InputCursor _cursor;

    protected InputStepHandler(Delegate handler, int user, ulong map, InputCursor cursor)
        : base(handler)
    {
        User = user;
        Map = map;
        _cursor = cursor;
    }

    internal int User { get; }

    internal ulong Map { get; }

    /// <summary>Samples the step and runs the handler with it; a reader whose user or map is gone runs nothing.</summary>
    internal void Step()
    {
        if (_cursor.TrySample(out InputStepSamples samples))
            Run(in samples);
    }

    /// <summary>A disabled owner's step is sampled and dropped, so enabling it again brings no backlog.</summary>
    internal override void OnSkipped() => _cursor.TrySample(out _);

    internal override void OnRemoved() => _cursor.Release();

    protected abstract void Run(in InputStepSamples samples);
}

internal sealed class InputStepHandler<THandler> : InputStepHandler
    where THandler : Delegate
{
    private readonly THandler _handler;
    private readonly InputStepInvoker<THandler> _invoker;

    internal InputStepHandler(THandler handler, InputStepInvoker<THandler> invoker, int user, ulong map, InputCursor cursor)
        : base(handler, user, map, cursor)
    {
        _handler = handler;
        _invoker = invoker;
    }

    internal override Delegate Delegate => _handler;

    protected override void Run(in InputStepSamples samples) => _invoker(_handler, in samples);
}
