namespace Acacia.Editor.Build;

/// <summary>
/// Runs around every player build the editor makes. The editor finds each
/// subclass in the loaded editor code by its base class and creates it with
/// its parameterless constructor for each call. Processors run in
/// <c>[ExecutionOrder]</c> order, lowest first; equal ones in assembly reference
/// order, then by type full name.
/// </summary>
public abstract class BuildProcessor
{
    /// <summary>Before the player build starts. A throw fails the build, which then does not run.</summary>
    public virtual void OnPreprocessBuild(BuildProfile profile)
    {
    }

    /// <summary>After the player build finished, with its report, whether it succeeded or not.</summary>
    public virtual void OnPostprocessBuild(BuildReport report)
    {
    }
}
