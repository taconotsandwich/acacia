namespace Acacia.Engine.Serialization;

/// <summary>
/// An <c>AVAL</c> datetime value: the text Rust stores for a TOML datetime, kept apart from a
/// string so it writes back under the datetime tag.
/// </summary>
internal readonly record struct AvalDatetime(string Text);
