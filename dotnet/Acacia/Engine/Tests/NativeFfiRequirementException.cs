namespace Acacia.Engine.Tests;

internal sealed class NativeFfiRequirementException : InvalidOperationException
{
    internal NativeFfiRequirementException(string diagnosticCode, string message)
        : base($"{diagnosticCode}: {message}")
    {
        DiagnosticCode = diagnosticCode;
    }

    internal string DiagnosticCode { get; }
}
