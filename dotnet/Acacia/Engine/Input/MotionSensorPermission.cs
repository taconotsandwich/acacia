namespace Acacia.Engine.Input;

/// <summary>Whether the app may read the device's motion sensors.</summary>
public enum MotionSensorPermission : byte
{
    /// <summary>Nobody has asked to read motion sensors yet.</summary>
    Undetermined = 0,

    /// <summary>A permission request is waiting for the user or for a user gesture.</summary>
    Pending = 1,

    /// <summary>The platform allows reading motion sensors.</summary>
    Granted = 2,

    /// <summary>The user, policy, or platform does not provide motion sensors.</summary>
    Denied = 3,
}
