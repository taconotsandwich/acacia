namespace Acacia.Engine;

/// <summary>
/// Called once, on every live behaviour, after the application has been asked to exit and before anything is torn down.
/// </summary>
public interface IOnApplicationQuit
{
    void OnApplicationQuit();
}
