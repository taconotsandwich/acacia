namespace Acacia.Engine;

/// <summary>
/// Called when the platform warns that memory is low, so the script can let go of what it can rebuild. Only iOS and
/// Android send the warning.
/// </summary>
public interface IOnLowMemory
{
    void OnLowMemory();
}
