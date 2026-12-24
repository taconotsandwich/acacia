using System.Text;
using Acacia.Engine.Input;
using Acacia.Engine.Mathematics;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

/// Text sessions driven through the test world's keyboard: the platform's
/// composition and commits reach the session, Enter and Escape outside a
/// composition submit and cancel, sessions end one by one or with the script
/// session, a session asks only for a kind of text the enum names, and a
/// blocking session keeps the keyboard from driving actions.
public sealed class TextInputSessionTests
{
    private const string Gameplay =
        """{"maps":{"Gameplay":{"actions":{"Jump":{"type":"Button","bindings":[{"path":"Keyboard/Space"}]}}}}}""";

    private static readonly ulong JumpId = XxHash64.Hash(Encoding.UTF8.GetBytes("Gameplay/Jump"));

    private static bool IsAvailable =>
        NativeInputWorld.IsAvailable
        && NativeFfiFixture.IsAvailable("text-input-session", "acacia_input_text_session_begin");

    [Fact]
    public void PreeditIsVisibleToTheSession()
    {
        if (!IsAvailable)
            return;

        Run(world =>
        {
            using TextInputSession session = Input.Input.BeginTextInput(
                new TextInputOptions(new Rect(10f, 20f, 2f, 16f))
            );
            Assert.False(session.IsComposing);

            world.Text(NativeInputWorld.TextFact.CompositionEnabled);
            // "日本" is six UTF-8 bytes; the platform selects the second character.
            world.Text(NativeInputWorld.TextFact.Preedit, "日本", (3, 6));
            Assert.True(session.IsComposing);
            Assert.Equal("日本", session.Composition);
            Assert.Equal(new Range(1, 2), session.CompositionSelection);
            Assert.Equal(string.Empty, session.CommittedThisFrame);

            world.Text(NativeInputWorld.TextFact.Preedit, "日本語");
            Assert.Equal(new Range(3, 3), session.CompositionSelection);

            world.Text(NativeInputWorld.TextFact.Commit, "日本語");
            Assert.False(session.IsComposing);
            Assert.Equal(string.Empty, session.Composition);
            Assert.Equal("日本語", session.CommittedThisFrame);

            world.HoldKeys();
            Assert.Equal(string.Empty, session.CommittedThisFrame);
        });
    }

    [Fact]
    public void SessionsEndOneByOne()
    {
        if (!IsAvailable)
            return;

        Run(_ =>
        {
            TextInputSession first = Input.Input.BeginTextInput(
                new TextInputOptions(default, BlockGameplayKeys: false)
            );
            TextInputSession second = Input.Input.BeginTextInput(new TextInputOptions(new Rect(4f, 8f, 1f, 12f)));

            first.Dispose();
            first.Dispose();
            Assert.False(first.IsActive);
            Assert.True(second.IsActive);

            second.SetCandidateArea(default);
            second.Dispose();
            Assert.False(second.IsActive);
            Assert.Throws<InvalidOperationException>(() => second.SetCandidateArea(new Rect(0f, 0f, 1f, 1f)));
        });
    }

    [Fact]
    public void EndingTheScriptSessionEndsItsTextSessions()
    {
        if (!IsAvailable)
            return;

        Run(world =>
        {
            TextInputSession session = Input.Input.BeginTextInput(new TextInputOptions(default));
            world.Text(NativeInputWorld.TextFact.Commit, "a");

            InputSession.End();

            Assert.False(session.IsActive);
            Assert.Equal(string.Empty, session.CommittedThisFrame);
            session.Dispose();
        });
    }

    [Fact]
    public void BlockingSessionKeepsTheKeyboardFromActionsButNotFromReads()
    {
        if (!IsAvailable)
            return;

        Run(world =>
        {
            world.HoldKeys("Space");
            Assert.True(JumpIsPressed());

            TextInputSession session = Input.Input.BeginTextInput(new TextInputOptions(default));
            world.HoldKeys("Space");
            Assert.False(JumpIsPressed());
            Assert.True(Keyboard.Current.IsPressed(Key.Space));

            session.Dispose();
            world.HoldKeys("Space");
            Assert.False(JumpIsPressed());

            world.HoldKeys();
            world.HoldKeys("Space");
            Assert.True(JumpIsPressed());
        });
    }

    [Fact]
    public void SessionThatDoesNotBlockLeavesActionsAlone()
    {
        if (!IsAvailable)
            return;

        Run(world =>
        {
            using TextInputSession session = Input.Input.BeginTextInput(
                new TextInputOptions(default, BlockGameplayKeys: false)
            );
            world.HoldKeys("Space");
            Assert.True(JumpIsPressed());
        });
    }

    [Fact]
    public void EnterSubmitsAndEscapeCancelsOutsideAComposition()
    {
        if (!IsAvailable)
            return;

        Run(world =>
        {
            TextInputSession session = Input.Input.BeginTextInput(new TextInputOptions(default));
            world.HoldKeys("Enter");
            Assert.True(session.SubmittedThisFrame);
            Assert.False(session.CancelledThisFrame);
            world.HoldKeys("Enter");
            Assert.False(session.SubmittedThisFrame);

            world.HoldKeys("Escape");
            Assert.True(session.CancelledThisFrame);
            Assert.False(session.SubmittedThisFrame);
            Assert.True(session.IsActive);
            world.HoldKeys();
            Assert.False(session.CancelledThisFrame);

            world.Text(NativeInputWorld.TextFact.Preedit, "ni");
            world.HoldKeys("Enter");
            Assert.False(session.SubmittedThisFrame);
            world.Text(NativeInputWorld.TextFact.Commit, "ni");
            world.HoldKeys("Escape");
            Assert.True(session.CancelledThisFrame);

            world.HoldKeys("Enter");
            session.Dispose();
            Assert.False(session.SubmittedThisFrame);
        });
    }

    [Fact]
    public void CandidateAreaMustBeFinite()
    {
        if (!IsAvailable)
            return;

        Run(_ =>
        {
            Assert.Throws<InvalidOperationException>(() =>
                Input.Input.BeginTextInput(new TextInputOptions(new Rect(float.NaN, 0f, 1f, 1f)))
            );
            using TextInputSession session = Input.Input.BeginTextInput(new TextInputOptions(default));
            Assert.Throws<InvalidOperationException>(() =>
                session.SetCandidateArea(new Rect(0f, float.PositiveInfinity, 1f, 1f))
            );
            Assert.True(session.IsActive);
        });
    }

    [Fact]
    public void PurposeMustNameAKindOfText()
    {
        if (!IsAvailable)
            return;

        Run(_ =>
        {
            using TextInputSession session = Input.Input.BeginTextInput(
                new TextInputOptions(default, Purpose: TextInputPurpose.Password)
            );
            Assert.True(session.IsActive);
            Assert.Throws<ArgumentOutOfRangeException>(() =>
                Input.Input.BeginTextInput(new TextInputOptions(default, Purpose: (TextInputPurpose)8))
            );
        });
    }

    private static bool JumpIsPressed()
    {
        byte pressed = NativeMethods.acacia_input_is_pressed(0, JumpId);
        InputGuards.RequireBoolByte(pressed, nameof(pressed));
        return pressed != 0;
    }

    private static void Run(Action<NativeInputWorld> body)
    {
        using NativeInputWorld world = NativeInputWorld.Install();
        world.LoadActions(Gameplay);
        _ = Input.Input.PrimaryUser.PushContext(
            new InputActionMap(XxHash64.Hash(Encoding.UTF8.GetBytes("Gameplay")), "Gameplay")
        );
        try
        {
            body(world);
        }
        finally
        {
            // Ends every text session and pops every context while the world is installed.
            InputSession.End();
        }
    }
}
