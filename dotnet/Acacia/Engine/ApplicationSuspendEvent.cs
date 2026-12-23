namespace Acacia.Engine;

/// <summary>Raised when the platform suspends or resumes the application.</summary>
public readonly record struct ApplicationSuspendEvent(bool Suspended);
