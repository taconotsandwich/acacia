using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Input;

/// <summary>How a <see cref="TextInputSession"/> takes text.</summary>
/// <param name="CandidateArea">
/// Where the input method composes, in the main window's physical pixels; the
/// platform shows its candidates next to it. The default rectangle lets the
/// platform place them.
/// </param>
/// <param name="BlockGameplayKeys">
/// Whether the keyboard drives no action while the session is open, so typing
/// into a chat box does not also move the player. Keys, committed text and
/// the composition still read.
/// </param>
public readonly record struct TextInputOptions(Rect CandidateArea, bool BlockGameplayKeys = true);
