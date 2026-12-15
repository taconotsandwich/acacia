using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

/// <summary>What <see cref="ComponentEditor{T}"/>'s <c>Validate</c> makes of a proposed commit.</summary>
public readonly struct ValidationResult
{
    private readonly string? message;

    private ValidationResult(string message, Action? fix)
    {
        this.message = message;
        Fix = fix;
    }

    /// <summary>The commit goes ahead.</summary>
    public static ValidationResult Ok => default;

    public bool IsOk => message is null;

    /// <summary>Why the commit was refused; empty when it was not.</summary>
    public string Message => message ?? string.Empty;

    internal Action? Fix { get; }

    /// <summary>
    /// Refuse the commit and report <paramref name="message"/>. With
    /// <paramref name="fix"/>, which sets fields on the target, the commit goes
    /// ahead with the fixed values instead of being dropped.
    /// </summary>
    public static ValidationResult Refuse(string message, Action? fix = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(message);
        return new ValidationResult(message, fix);
    }
}
