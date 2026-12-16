namespace Acacia.Engine.UI;

/// <summary>Why an action-stream read could not be served.</summary>
internal enum UIActionReadErrorKind : uint
{
    InvalidCursor = 0,
    CursorOverrun = 1,
}
