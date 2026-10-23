using System.Numerics;
using System.Text;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

/// Records the Jump state of each fixed step it runs.
internal sealed partial class InputFixedStepListenerScript : AcaciaScript
{
    internal List<string> Steps { get; } = new();

    internal void OnStep(uint tick, InputButtonState jump, Vector2 move) =>
        Steps.Add(InputFixedStepTests.Describe(jump, move));
}

/// FixedStep subscriptions driven through the test world's real bindings:
/// Gameplay binds Jump to Space and Move to WASD, Menu binds Confirm to Space.
/// Each step is a frame handler as the generator writes them, built by hand.
public sealed class InputFixedStepTests
{
    private const string GameplayAndMenu =
        """{"maps":{"Gameplay":{"actions":{"Jump":{"type":"Button","bindings":[{"path":"Keyboard/Space"}]},"Move":{"type":"Vector2","bindings":[{"composite":"Directions","parts":{"up":"Keyboard/KeyW","down":"Keyboard/KeyS","left":"Keyboard/KeyA","right":"Keyboard/KeyD"}}]}}},"Menu":{"actions":{"Confirm":{"type":"Button","bindings":[{"path":"Keyboard/Space"}]}}}}}""";

    private static readonly ulong GameplayId = Hash("Gameplay");
    private static readonly ulong JumpId = Hash("Gameplay/Jump");
    private static readonly ulong MoveId = Hash("Gameplay/Move");

    internal delegate void StepHandler(uint tick, InputButtonState jump, Vector2 move);

    private static readonly InputStepInvoker<StepHandler> Invoker =
        static (StepHandler handler, in InputStepSamples samples) =>
            handler(samples.Tick, samples.Button(JumpId), samples.Read(MoveId, InputTypes.Vector2));

    private static ulong Hash(string key) => XxHash64.Hash(Encoding.UTF8.GetBytes(key));

    private static InputActionMap Map(string name) => new(Hash(name), name);

    internal static string Describe(InputButtonState jump, Vector2 move) =>
        FormattableString.Invariant($"pressed={jump.IsPressed} count={jump.PressCount} released={jump.WasReleased} move={move.X},{move.Y}");

    private static void Subscribe(StepHandler handler) =>
        InputFixedStep.Add(Input.PrimaryUser, GameplayId, "Gameplay", handler, Invoker);

    private static void Unsubscribe(StepHandler handler) =>
        InputFixedStep.Remove(Input.PrimaryUser, GameplayId, handler);

    [Fact]
    public void TwoFixedStepsInOneFrameSeeThePressOnce()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        var steps = new List<string>();
        void OnStep(uint tick, InputButtonState jump, Vector2 move) => steps.Add(Describe(jump, move));

        Run(world =>
        {
            Subscribe(OnStep);
            world.HoldKeys("Space");
            world.StepFixed();
            world.StepFixed();
            world.HoldKeys();
            world.StepFixed();
        });

        Assert.Equal(
            new[]
            {
                "pressed=True count=1 released=False move=0,0",
                "pressed=True count=0 released=False move=0,0",
                "pressed=False count=0 released=True move=0,0",
            },
            steps);
    }

    [Fact]
    public void BlockedMapGivesANeutralFrameAndReportsTheRelease()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        var steps = new List<string>();
        void OnStep(uint tick, InputButtonState jump, Vector2 move) => steps.Add(Describe(jump, move));

        Run(world =>
        {
            Subscribe(OnStep);
            world.HoldKeys("Space", "KeyD");
            world.StepFixed();
            _ = Input.PrimaryUser.PushContext(Map("Menu"), priority: 10, InputBlocking.All);
            world.HoldKeys("Space", "KeyD");
            world.StepFixed();
        });

        Assert.Equal(
            new[]
            {
                "pressed=True count=1 released=False move=1,0",
                "pressed=False count=0 released=True move=0,0",
            },
            steps);
    }

    [Fact]
    public void FrameTickIsTheFixedTickCount()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        var ticks = new List<uint>();
        var clock = new List<uint>();
        void OnStep(uint tick, InputButtonState jump, Vector2 move)
        {
            ticks.Add(tick);
            clock.Add((uint)Time.FixedTickCount);
        }

        Run(world =>
        {
            Subscribe(OnStep);
            world.HoldKeys();
            world.StepFixed();
            world.StepFixed();
        });

        Assert.Equal(clock, ticks);
        Assert.Equal(ticks[0] + 1, ticks[1]);
    }

    [Fact]
    public void EachHandlerReadsTheStepThroughItsOwnCursor()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        var first = new List<string>();
        var second = new List<string>();
        void OnFirst(uint tick, InputButtonState jump, Vector2 move) => first.Add(Describe(jump, move));
        void OnSecond(uint tick, InputButtonState jump, Vector2 move) => second.Add(Describe(jump, move));

        Run(world =>
        {
            Subscribe(OnFirst);
            Subscribe(OnSecond);
            world.HoldKeys("Space");
            world.StepFixed();
        });

        string pressed = "pressed=True count=1 released=False move=0,0";
        Assert.Equal(new[] { pressed }, first);
        Assert.Equal(new[] { pressed }, second);
    }

    [Fact]
    public void RemovedHandlerStopsRunning()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        int steps = 0;
        void OnStep(uint tick, InputButtonState jump, Vector2 move) => steps++;

        Run(world =>
        {
            Subscribe(OnStep);
            world.HoldKeys();
            world.StepFixed();
            Unsubscribe(OnStep);
            Unsubscribe(OnStep);
            world.StepFixed();
        });

        Assert.Equal(1, steps);
    }

    [Fact]
    public void DisabledOwnerDropsItsStepsSoEnablingBringsNoBacklog()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        var script = new InputFixedStepListenerScript();

        Run(world =>
        {
            using var scripts = new InputHandlerOwnershipTests.LiveScripts();
            ulong handle = scripts.Add(script);
            scripts.Enable(handle);
            Subscribe(script.OnStep);
            world.HoldKeys("Space");
            world.StepFixed();

            scripts.Disable(handle);
            world.HoldKeys();
            world.HoldKeys("Space");
            world.StepFixed();

            scripts.Enable(handle);
            world.StepFixed();
        });

        Assert.Equal(
            new[]
            {
                "pressed=True count=1 released=False move=0,0",
                "pressed=True count=0 released=False move=0,0",
            },
            script.Steps);
    }

    [Fact]
    public void SubscribingNeedsAUserAndAHandler()
    {
        if (!NativeInputWorld.IsAvailable)
            return;
        static void OnStep(uint tick, InputButtonState jump, Vector2 move)
        {
        }

        Run(world =>
        {
            Assert.Throws<InvalidOperationException>(
                () => InputFixedStep.Add<StepHandler>(default, GameplayId, "Gameplay", OnStep, Invoker));
            Assert.Throws<ArgumentNullException>(
                () => InputFixedStep.Add<StepHandler>(Input.PrimaryUser, GameplayId, "Gameplay", null, Invoker));
            InvalidOperationException missing = Assert.Throws<InvalidOperationException>(
                () => InputFixedStep.Add<StepHandler>(Input.PrimaryUser, Hash("Missing"), "Missing", OnStep, Invoker));
            Assert.Contains("'Missing'", missing.Message);
            InputFixedStep.Remove<StepHandler>(default, GameplayId, OnStep);
            InputFixedStep.Remove<StepHandler>(Input.PrimaryUser, GameplayId, null);
        });
    }

    [Fact]
    public void ButtonStateDerivesWasPressedFromItsCount()
    {
        var held = new InputButtonState(isPressed: true, pressCount: 0, wasReleased: false);
        var tapped = new InputButtonState(isPressed: false, pressCount: 2, wasReleased: true);

        Assert.True(held.IsPressed);
        Assert.False(held.WasPressed);
        Assert.True(tapped.WasPressed);
        Assert.Equal(2, tapped.PressCount);
        Assert.True(tapped.WasReleased);
        Assert.Equal(default, new InputButtonState(false, 0, false));
        Assert.NotEqual(held, tapped);
        Assert.Throws<ArgumentOutOfRangeException>(() => new InputButtonState(true, -1, false));
    }

    private static void Run(Action<NativeInputWorld> body)
    {
        using NativeInputWorld world = NativeInputWorld.Install();
        world.LoadActions(GameplayAndMenu);
        _ = Input.PrimaryUser.PushContext(Map("Gameplay"));
        try
        {
            body(world);
        }
        finally
        {
            // Releases every reader and pops every context while the world is installed.
            InputSession.End();
        }
    }
}
