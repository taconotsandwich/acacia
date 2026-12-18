using Acacia.Engine;
using Acacia.Engine.Input;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Window;

public sealed partial class RuntimeApiProbe : AcaciaScript3D, IUpdate
{
    public string Status = "";
    public int WindowWidth = 0;
    public int WindowHeight = 0;
    public int WindowCount = 0;
    public bool WindowFocused = false;
    public bool KeyboardAvailable = false;
    public bool MouseAvailable = false;
    public bool SpaceHeld = false;
    public bool LeftHeld = false;
    public float MouseX = 0f;
    public float MouseY = 0f;
    public int MeshResidentCount = -1;

    public void Update()
    {
        try
        {
            Window main = Application.MainWindow;
            WindowWidth = main.Width;
            WindowHeight = main.Height;
            WindowCount = Window.All.Count;
            WindowFocused = main.Focused;

            KeyboardAvailable = Keyboard.Current.IsAvailable;
            MouseAvailable = Mouse.Current.IsAvailable;
            SpaceHeld = Keyboard.Current.IsPressed(Key.Space);

            System.Numerics.Vector2 mouse = Mouse.Current.Position;
            MouseX = mouse.X;
            MouseY = mouse.Y;
            LeftHeld = Mouse.Current.IsPressed(MouseButton.Left);

            MeshResidentCount = Assets.ResidentCount<MeshAsset>();
            Status = "ok";
        }
        catch (System.Exception ex)
        {
            Status = ex.GetType().Name + ": " + ex.Message;
        }
    }
}
