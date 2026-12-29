using System.Runtime.InteropServices;
using System.Text;

namespace Mooxel;

/// <summary>Matches `Status` in crates/mx-engine/src/lib.rs.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct Status
{
    public double Time;
    public double Duration;
    public ulong Frame;
    public ulong Message;
    public uint Width;
    public uint Height;
    public uint Playing;
    public uint Busy;
    public ulong Opened;
}

/// <summary>The Rust engine (mx_engine). Playback runs on its own thread, so no call here waits for it.</summary>
public sealed class Engine : IDisposable
{
    private const string Library = "mx_engine";
    private IntPtr handle = mx_engine_new();

    public void Open(string path) => mx_engine_open(Handle, path);
    public void PlayPause() => mx_engine_play_pause(Handle);
    public void Seek(double time) => mx_engine_seek(Handle, time);
    public void SetArea(uint width, uint height) => mx_engine_area(Handle, width, height);

    public Status Status()
    {
        mx_engine_status(Handle, out var status);
        return status;
    }

    /// <summary>Copies the newest frame (premultiplied BGRA). False if it is not the size of the array.</summary>
    public bool CopyFrame(byte[] pixels) => mx_engine_frame(Handle, pixels, (nuint)pixels.Length) == 1;

    public string Message()
    {
        var text = new byte[2000];
        var length = mx_engine_message(Handle, text, (nuint)text.Length);
        return Encoding.UTF8.GetString(text, 0, (int)length);
    }

    /// <summary>One line per clip, top layer first: start, end and name, with tabs between.</summary>
    public string Clips()
    {
        var text = new byte[(int)mx_engine_clips(Handle, null, 0)];
        var length = (int)mx_engine_clips(Handle, text, (nuint)text.Length);
        return length <= text.Length ? Encoding.UTF8.GetString(text, 0, length) : "";
    }

    public void Dispose()
    {
        if (handle != IntPtr.Zero)
        {
            mx_engine_free(handle);
            handle = IntPtr.Zero;
        }
    }

    private IntPtr Handle => handle != IntPtr.Zero ? handle : throw new ObjectDisposedException(nameof(Engine));

    [DllImport(Library)] private static extern IntPtr mx_engine_new();
    [DllImport(Library)] private static extern void mx_engine_free(IntPtr engine);
    [DllImport(Library)] private static extern void mx_engine_open(IntPtr engine, [MarshalAs(UnmanagedType.LPUTF8Str)] string path);
    [DllImport(Library)] private static extern void mx_engine_play_pause(IntPtr engine);
    [DllImport(Library)] private static extern void mx_engine_seek(IntPtr engine, double time);
    [DllImport(Library)] private static extern void mx_engine_area(IntPtr engine, uint width, uint height);
    [DllImport(Library)] private static extern void mx_engine_status(IntPtr engine, out Status status);
    [DllImport(Library)] private static extern int mx_engine_frame(IntPtr engine, byte[] pixels, nuint length);
    [DllImport(Library)] private static extern nuint mx_engine_clips(IntPtr engine, byte[]? text, nuint length);
    [DllImport(Library)] private static extern nuint mx_engine_message(IntPtr engine, byte[] text, nuint length);
}
