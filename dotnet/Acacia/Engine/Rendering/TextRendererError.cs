#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Why a value of a <see cref="TextRenderer"/> was refused.</summary>
public enum TextRendererError : byte
{
    /// <summary>The font size is not finite or not above zero.</summary>
    InvalidFontSize = 0,

    /// <summary>The pixels per unit are not finite or not above zero.</summary>
    InvalidPixelsPerUnit = 1,

    /// <summary>The wrap width is not finite or is below zero.</summary>
    InvalidMaxWidth = 2,

    /// <summary>A color channel is not from 0 to 1.</summary>
    InvalidColor = 3,
}
