// Minimal headless input-injection probe. Reflects the live keyboard into public
// fields and nudges its transform one unit per tick a key is held. It has no game
// logic, physics, or win condition: its only job is to let a test assert that the
// editor's SendInput route (a virtual keyboard) delivers raw key state and text
// to a script reading the normal Keyboard and text session APIs, with correct
// held / release / press-edge semantics. Namespaceless so the simple class name
// is its field-map name.

using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Input;

public sealed partial class InputProbe : AcaciaScript3D, IUpdate
{
    /// Advances by one unit each tick ArrowRight is held, back for ArrowLeft.
    public float X = 0f;

    /// The keyboard state observed this tick (held / level).
    public bool RightHeld = false;
    public bool LeftHeld = false;
    public bool SpaceHeld = false;

    public string Text = "";
    public int TextEvents = 0;
    public bool MouseLeftStarted = false;
    public bool MouseLeftHeld = false;
    public bool MouseLeftCanceled = false;
    public float MouseX = 0f;
    public float MouseY = 0f;

    /// Fresh Space presses (edge): increments only on the tick Space transitions
    /// from up to down, proving edge detection works on top of held state.
    public int SpacePresses = 0;

    private bool _spaceLast;

    // Ending play or a reload ends it, so a probe that outlives that opens another.
    private TextInputSession? _text;

    public void Update()
    {
        RightHeld = Keyboard.Current.IsPressed(Key.ArrowRight);
        LeftHeld = Keyboard.Current.IsPressed(Key.ArrowLeft);
        SpaceHeld = Keyboard.Current.IsPressed(Key.Space);
        if (_text is not { IsActive: true })
            _text = Input.BeginTextInput(new TextInputOptions(default, BlockGameplayKeys: false));
        string text = _text.CommittedThisFrame;
        if (text.Length > 0)
        {
            Text += text;
            TextEvents++;
        }
        MouseLeftStarted = Mouse.Current.StartedThisFrame(MouseButton.Left);
        MouseLeftHeld = Mouse.Current.IsPressed(MouseButton.Left);
        MouseLeftCanceled = Mouse.Current.CanceledThisFrame(MouseButton.Left);
        MouseX = Mouse.Current.Position.X;
        MouseY = Mouse.Current.Position.Y;

        if (RightHeld)
            X += 1f;
        if (LeftHeld)
            X -= 1f;
        if (SpaceHeld && !_spaceLast)
            SpacePresses++;
        _spaceLast = SpaceHeld;

        Transform3D.LocalPosition = new Vector3(X, 0f, 0f);
    }
}
