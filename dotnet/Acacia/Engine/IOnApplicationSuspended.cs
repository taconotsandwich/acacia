namespace Acacia.Engine;

/// <summary>
/// Called when the platform suspends the application: Android stops its activity, iOS moves it out of the foreground,
/// a browser puts the page in its back/forward cache. A desktop application is never suspended. The platform may end a
/// suspended application without another callback, so this is the place to save.
/// </summary>
public interface IOnApplicationSuspended
{
    void OnApplicationSuspended();
}
