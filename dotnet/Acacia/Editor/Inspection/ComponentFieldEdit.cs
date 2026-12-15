using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

/// <summary>One field a hook set: its path and its value in the inspector's text form.</summary>
internal sealed record ComponentFieldEdit(string Path, string Value);
