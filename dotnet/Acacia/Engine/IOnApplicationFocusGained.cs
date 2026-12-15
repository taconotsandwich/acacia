namespace Acacia.Engine;

/// <summary>
/// Called when the application gains input focus: it held no focused window and now holds at least one. Moving focus
/// between two windows of the same application is not a gain.
/// </summary>
public interface IOnApplicationFocusGained
{
    void OnApplicationFocusGained();
}
