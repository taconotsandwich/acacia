using Acacia.Engine;

public partial class GameplayCounter : AcaciaScript, IAwake, IUpdate
{
    public static int Updates;
    public static int AwakeCalls;
    public static int PressedUpdates;

    public void Awake()
    {
        AwakeCalls++;
        QualificationMarkers.Write("gameplay-ran.txt", "awake");
    }

    public void Update()
    {
        Updates++;
        if (Mouse.Current.IsPressed(MouseButton.Left)) PressedUpdates++;
        Events.Send(new GameplayPulse(Updates));
    }
}

public readonly record struct GameplayPulse(int Updates);
