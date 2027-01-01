using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Input;

/// <summary>How a <see cref="TextInputSession"/> takes text.</summary>
/// <param name="CandidateArea">
/// Where the input method composes, in the main window's physical pixels; the
/// platform shows its candidates next to it. <see langword="null"/> lets the
/// platform place them.
/// </param>
/// <param name="BlockGameplayKeys">
/// Whether the keyboard drives no action while the session is open, so typing
/// into a chat box does not also move the player. Keys, committed text and
/// the composition still read.
/// </param>
/// <param name="Purpose">
/// The kind of text the session asks for. It picks the layout of the
/// platform's soft keyboard and of the engine's on-screen keyboard, which
/// shows a password's draft hidden.
/// </param>
public readonly record struct TextInputOptions(
    Rect? CandidateArea = null,
    bool BlockGameplayKeys = true,
    TextInputPurpose Purpose = TextInputPurpose.Text
)
{
    // Stored the other way round, so the zero value blocks them.
    private readonly bool _passesGameplayKeys = !BlockGameplayKeys;

    public bool BlockGameplayKeys
    {
        get => !_passesGameplayKeys;
        init => _passesGameplayKeys = !value;
    }
}
