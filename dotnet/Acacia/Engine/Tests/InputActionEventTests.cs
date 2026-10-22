using System.Text;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

/// Action events driven through a real binding: the test world loads a
/// Gameplay map whose Jump button is bound to Space, and each frame holds the
/// keys a test names.
public sealed class InputActionEventTests
{
    private const string JumpOnSpace =
        """{"maps":{"Gameplay":{"actions":{"Jump":{"type":"Button","bindings":[{"path":"Keyboard/Space"}]}}}}}""";

    private static readonly ulong JumpId = XxHash64.Hash(Encoding.UTF8.GetBytes("Gameplay/Jump"));

    private static InputAction<bool> Jump() => new(Input.PrimaryUser, JumpId, "Gameplay/Jump", InputTypes.Button);

    [Fact]
    public void PerformedHandlerRunsOncePerPress()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        int performed = 0;
        void OnPerformed(in InputActionContext<bool> context) => performed++;

        RunWithJumpOnSpace(world =>
        {
            Jump().Performed += OnPerformed;
            for (int frame = 0; frame < 3; frame++)
                Frame(world, "Space");
            Frame(world);
        });

        Assert.Equal(1, performed);
    }

    [Fact]
    public void ActuatedHandlerRunsEveryHeldFrameAfterThePhaseHandlers()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        var log = new List<string>();
        int frame = 0;
        void Record(string name, in InputActionContext<bool> context) =>
            log.Add($"{frame} {name} {context.Phase} {context.Value}");
        void OnStarted(in InputActionContext<bool> context) => Record("Started", context);
        void OnPerformed(in InputActionContext<bool> context) => Record("Performed", context);
        void OnActuated(in InputActionContext<bool> context) => Record("Actuated", context);
        void OnCanceled(in InputActionContext<bool> context) => Record("Canceled", context);

        RunWithJumpOnSpace(world =>
        {
            InputAction<bool> jump = Jump();
            // Subscribed in reverse, so the order comes from the frame, not from subscription.
            jump.Canceled += OnCanceled;
            jump.Actuated += OnActuated;
            jump.Performed += OnPerformed;
            jump.Started += OnStarted;
            for (frame = 1; frame <= 3; frame++)
                Frame(world, "Space");
            Frame(world);
        });

        Assert.Equal(
            new[]
            {
                "1 Started Started True",
                "1 Performed Performed True",
                "1 Actuated Performed True",
                "2 Actuated Performed True",
                "3 Actuated Performed True",
                "4 Canceled Canceled False",
            },
            log);
    }

    [Fact]
    public void UnsubscribeInsideAHandlerIsSafe()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        int started = 0;
        int actuated = 0;
        void OnActuated(in InputActionContext<bool> context) => actuated++;
        void OnStarted(in InputActionContext<bool> context)
        {
            started++;
            // Removes itself and a handler the same frame has yet to reach.
            context.Action.Started -= OnStarted;
            context.Action.Actuated -= OnActuated;
        }

        RunWithJumpOnSpace(world =>
        {
            InputAction<bool> jump = Jump();
            jump.Started += OnStarted;
            jump.Actuated += OnActuated;
            Frame(world, "Space");
            Frame(world);
            Frame(world, "Space");
        });

        Assert.Equal(1, started);
        Assert.Equal(0, actuated);
    }

    [Fact]
    public void HandlerAddedInsideAHandlerFirstRunsOnTheNextEvent()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        int late = 0;
        void OnLate(in InputActionContext<bool> context) => late++;
        void OnStarted(in InputActionContext<bool> context)
        {
            context.Action.Started -= OnStarted;
            context.Action.Started += OnLate;
        }

        RunWithJumpOnSpace(world =>
        {
            Jump().Started += OnStarted;
            Frame(world, "Space");
            Assert.Equal(0, late);
            Frame(world);
            Frame(world, "Space");
        });

        Assert.Equal(1, late);
    }

    [Fact]
    public void DefaultHandleRejectsSubscriptionAndIgnoresRemoval()
    {
        InputAction<bool> handle = default;
        void Handler(in InputActionContext<bool> context) { }

        Assert.Throws<InvalidOperationException>(() => handle.Performed += Handler);
        handle.Performed -= Handler;
    }

    private static void Frame(NativeInputWorld world, params string[] keys)
    {
        world.HoldKeys(keys);
        InputCallbackDispatcher.DrainAndDispatch();
    }

    private static void RunWithJumpOnSpace(Action<NativeInputWorld> body)
    {
        using NativeInputWorld world = NativeInputWorld.Install();
        world.LoadActions(JumpOnSpace);
        using InputContext gameplay = Input.PushContext(new InputContextOptions
        {
            Name = "Gameplay",
            Map = new InputActionMap(XxHash64.Hash(Encoding.UTF8.GetBytes("Gameplay")), "Gameplay"),
        });
        try
        {
            body(world);
        }
        finally
        {
            // Ends the session while the world is installed, so its handlers
            // and the context it pushed leave with it.
            InputSession.End();
        }
    }
}
