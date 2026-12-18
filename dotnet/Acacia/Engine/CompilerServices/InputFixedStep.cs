using System.ComponentModel;
using Acacia.Engine.Input;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// The subscriptions behind the generated per-map <c>FixedStep</c> events.
/// Each handler gets its own native reader, so handlers never take input
/// from each other, and runs once per fixed step, before <c>IFixedUpdate</c>,
/// with everything since its own previous step.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class InputFixedStep
{
    /// <summary>Subscribes <paramref name="handler"/> to the fixed steps of <paramref name="user"/>'s map.</summary>
    public static void Add<THandler>(
        InputUser user,
        ulong mapId,
        string mapName,
        THandler? handler,
        InputStepInvoker<THandler> invoker
    )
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
                NativeErrors.Describe($"Input map '{mapName}' has no fixed-step reader for {user}")
            );
        InputSession.Current.Handlers.AddStep(
            new InputStepHandler<THandler>(handler, invoker, index, mapId, new InputCursor(reader))
        );
    }

    /// <summary>
    /// Removes the last subscription of <paramref name="handler"/>; a default user or a null handler is a no-op, as for
    /// any event.
    /// </summary>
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
