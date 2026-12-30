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
    public ulong Revision;
    public ulong Saves;
    public uint Unsaved;
    public uint HasFile;
    public int Rate;
}

/// <summary>What to do with a clip; the numbers of `mx_engine_clip`.</summary>
public enum ClipOp : uint
{
    Split,
    Delete,
    RippleDelete,
    Duplicate,
}

/// <summary>How to trim; the numbers of `mx_engine_trim`.</summary>
public enum Trim : uint
{
    Start,
    End,
    RippleStart,
    RippleEnd,
    DragStart,
    DragEnd,
    Move,
    Roll,
    Slip,
    Slide,
}

public enum LayerOp : uint
{
    Rename,
    Hide,
    Show,
    Lock,
    Unlock,
    Up,
    Down,
}

public enum TimelineOp : uint
{
    Marker,
    In,
    Out,
    ClearInOut,
    MoveClips,
    MoveKeys,
    DeleteKeys,
    Volume,
    TransitionIn,
    TransitionOut,
    Track,
}

/// <summary>The Rust engine (mx_engine). Playback runs on its own thread, so no call here waits for it.</summary>
public sealed class Engine : IDisposable
{
    private const string Library = "mx_engine";
    private IntPtr handle = mx_engine_new();

    public void Open(string path) => mx_engine_open(Handle, path);
    public void PlayPause() => mx_engine_play_pause(Handle);
    public void Seek(double time) => mx_engine_seek(Handle, time);
    /// <summary>J (-1), K (0) and L (1).</summary>
    public void Shuttle(int way) => mx_engine_shuttle(Handle, way);
    public void SetLoop(bool on) => mx_engine_loop(Handle, on ? 1u : 0u);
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

    /// <summary>Trims the clip of a layer. `time` is where something was dropped, or for Slip and Slide the frames to
    /// go by.</summary>
    public void TrimClip(string id, Trim how, double time = 0) => mx_engine_trim(Handle, id, (uint)how, time);
    /// <summary>Splits at the playhead, deletes or duplicates the clip of a layer. An empty id splits every clip
    /// under the playhead.</summary>
    public void EditClip(string id, ClipOp how) => mx_engine_clip(Handle, id, (uint)how);
    /// <summary>Renames, hides, locks or moves the track of a layer.</summary>
    public void EditLayer(string id, LayerOp how, string name = "") => mx_engine_layer(Handle, id, (uint)how, name);
    /// <summary>Markers, in and out, moving several clips, keyframes and volume. `ids` have line breaks between.</summary>
    public void EditTimeline(string ids, TimelineOp how, double a = 0, double b = 0) =>
        mx_engine_timeline(Handle, ids, (uint)how, a, b);

    /// <summary>In point, out point (empty if unset) and marker times, with tabs between.</summary>
    public string Marks()
    {
        var text = new byte[(int)mx_engine_marks(Handle, null, 0)];
        var length = (int)mx_engine_marks(Handle, text, (nuint)text.Length);
        return length <= text.Length ? Encoding.UTF8.GetString(text, 0, length) : "";
    }

    public void Undo() => mx_engine_undo(Handle);
    public void Redo() => mx_engine_redo(Handle);

    /// <summary>Saves the project; with no path, to the file it came from. `Status().Saves` goes up when done.</summary>
    public void Save(string? path = null) => mx_engine_save(Handle, path);

    /// <summary>One line per clip, top layer first, with tabs between: id, lane, start, end, how far each edge can be
    /// dragged, 1 if it can be trimmed (else 0), keyframe times with commas between, 1 if hidden, 1 if locked, a/v/- for sound, video or other, volume percent, and name.</summary>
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
    [DllImport(Library)] private static extern void mx_engine_shuttle(IntPtr engine, int way);
    [DllImport(Library)] private static extern void mx_engine_loop(IntPtr engine, uint on);
    [DllImport(Library)] private static extern void mx_engine_area(IntPtr engine, uint width, uint height);
    [DllImport(Library)] private static extern void mx_engine_status(IntPtr engine, out Status status);
    [DllImport(Library)] private static extern int mx_engine_frame(IntPtr engine, byte[] pixels, nuint length);
    [DllImport(Library)] private static extern nuint mx_engine_clips(IntPtr engine, byte[]? text, nuint length);
    [DllImport(Library)] private static extern void mx_engine_trim(IntPtr engine, [MarshalAs(UnmanagedType.LPUTF8Str)] string id, uint how, double time);
    [DllImport(Library)] private static extern void mx_engine_clip(IntPtr engine, [MarshalAs(UnmanagedType.LPUTF8Str)] string id, uint how);
    [DllImport(Library)] private static extern void mx_engine_layer(IntPtr engine, [MarshalAs(UnmanagedType.LPUTF8Str)] string id, uint how, [MarshalAs(UnmanagedType.LPUTF8Str)] string name);
    [DllImport(Library)] private static extern nuint mx_engine_marks(IntPtr engine, byte[]? text, nuint length);
    [DllImport(Library)] private static extern void mx_engine_timeline(IntPtr engine, [MarshalAs(UnmanagedType.LPUTF8Str)] string ids, uint how, double a, double b);
    [DllImport(Library)] private static extern void mx_engine_undo(IntPtr engine);
    [DllImport(Library)] private static extern void mx_engine_redo(IntPtr engine);
    [DllImport(Library)] private static extern void mx_engine_save(IntPtr engine, [MarshalAs(UnmanagedType.LPUTF8Str)] string? path);
    [DllImport(Library)] private static extern nuint mx_engine_message(IntPtr engine, byte[] text, nuint length);
}
