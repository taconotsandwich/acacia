namespace Acacia.Engine.Input;

/// <summary>The value shape carried by an input action, intent, or control.</summary>
public enum InputValueKind : byte
{
    None = 0,
    Button = 1,
    Axis = 2,
    Vector2 = 3,
    Vector3 = 4,
    Quaternion = 5,
    Pose = 6,
    Custom = 255,
}
