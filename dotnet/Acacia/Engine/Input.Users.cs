namespace Acacia.Engine;

public static partial class Input
{
    public static unsafe IReadOnlyList<InputUser> Users
    {
        get
        {
            int count = NativeMethods.acacia_input_user_indices(IntPtr.Zero, 0);
            if (count <= 0)
                return Array.Empty<InputUser>();
            int[] indices = new int[count];
            fixed (int* ptr = indices)
            {
                if (NativeMethods.acacia_input_user_indices((IntPtr)ptr, count) != count)
                    throw new InvalidOperationException("Input users changed while reading.");
            }
            return Array.AsReadOnly(Array.ConvertAll(indices, index => new InputUser(index)));
        }
    }

    public static InputUser AddUser()
    {
        int index = NativeMethods.acacia_input_add_user();
        if (index < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Input user creation failed"));
        return new InputUser(index);
    }

    public static void RemoveUser(InputUser user)
    {
        StatusCode status = NativeMethods.acacia_input_remove_user(user.Index);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input user removal failed", status));
    }

    public static event InputDeviceChangedHandler DeviceChanged
    {
        add => InputEventSubscription.Add(-1, InputHandlerEvent.DeviceChanged, value);
        remove => InputEventSubscription.Remove(-1, InputHandlerEvent.DeviceChanged, value);
    }

    public static event InputUnpairedDeviceHandler UnpairedDeviceUsed
    {
        add => InputEventSubscription.Add(-1, InputHandlerEvent.UnpairedDeviceUsed, value);
        remove => InputEventSubscription.Remove(-1, InputHandlerEvent.UnpairedDeviceUsed, value);
    }
}
