using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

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

    /// <summary>
    /// Samples the step and runs the handler with it; a reader whose user or map is gone runs nothing.
    /// </summary>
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

    internal InputStepHandler(
        THandler handler,
        InputStepInvoker<THandler> invoker,
        int user,
        ulong map,
        InputCursor cursor
    )
        : base(handler, user, map, cursor)
    {
        _handler = handler;
        _invoker = invoker;
    }

    internal override Delegate Delegate => _handler;

    protected override void Run(in InputStepSamples samples) => _invoker(_handler, in samples);
}
