using System.Diagnostics;
using Mooxel;

var path = Path.Combine(Path.GetTempPath(), $"mx-check-{Environment.ProcessId}-é.json");
File.WriteAllText(path, """
    {"schema":"mooxel.project","version":1,"assets":[],"doc":{"v":1,"layers":[],"duration":30,
    "ratio":"16:9","bg":{"mode":"solid","color":"#FF0000"},"state":{},"p1":{}}}
    """);

using var engine = new Engine();

Status Until(string what, Func<Status, bool> done)
{
    var clock = Stopwatch.StartNew();
    while (true)
    {
        var status = engine.Status();
        if (done(status)) return status;
        if (clock.Elapsed.TotalSeconds > 60) throw new Exception($"{what}: {engine.Message()}");
        Thread.Sleep(5);
    }
}

engine.SetArea(320, 320);
engine.Open(path);
var first = Until("first frame", s => s.Frame > 0 && s.Busy == 0);
var pixels = new byte[first.Width * first.Height * 4];
if (first is not { Width: 320, Height: 180, Duration: 30 } || !engine.CopyFrame(pixels) || pixels[2] != 255 || pixels[0] != 0)
    throw new Exception($"wrong frame: {first.Width}x{first.Height}, {first.Duration} s");
engine.PlayPause();
Until("playing", s => s.Playing == 1 && s.Time > 0.2);
engine.PlayPause();
Until("paused", s => s.Playing == 0);
engine.Seek(10);
Until("seek", s => Math.Abs(s.Time - 10) < 0.04);
engine.Shuttle(-1);
Until("backwards", s => s.Rate == -1 && s.Time < 9.7);
engine.Shuttle(1);
engine.Shuttle(1);
Until("forward 2x", s => s.Rate == 2);
engine.Shuttle(0);
Until("stopped", s => s.Rate == 0);
engine.SetLoop(true);
engine.Seek(29.8);
engine.PlayPause();
Until("loop", s => s.Rate == 1 && s.Time < 1);
engine.PlayPause();
engine.SetLoop(false);

// A project with one clip, to trim and undo.
File.WriteAllText(path, """
    {"schema":"mooxel.project","version":1,"assets":[],"doc":{"v":1,"duration":10,"ratio":"16:9",
    "bg":{"mode":"solid","color":"#000000"},"layers":[{"id":"é1","type":"image","css":""}],
    "state":{"c":[{"id":"row-bg","left":"0px","width":"1000px"},{"id":"row-é1","left":"0px","width":"1000px"}]},"p1":{}}}
    """);
var revision = engine.Status().Revision;
engine.Open(path);
Until("second project", s => s.Revision == revision + 1 && s.Busy == 0);
engine.TrimClip("é1", Trim.DragEnd, 4);
Until("trim", s => s.Revision == revision + 2);
if (engine.Clips() != "é1\t0\t0.000\t4.000\t0.000\t10.000\t1\t\t0\t0\t-\t100\t0.00\t0.00\té1\n") throw new Exception($"wrong clips: {engine.Clips()}");
engine.Undo();
Until("undo", s => s.Revision == revision + 3);
engine.Redo();
Until("redo", s => s.Revision == revision + 4 && s is { Unsaved: 1, HasFile: 1 });
engine.EditClip("é1", ClipOp.Duplicate);
Until("duplicate", s => s.Revision == revision + 5 && s.Duration == 10);
engine.EditClip("el-new-1", ClipOp.RippleDelete);
Until("delete", s => s.Revision == revision + 6);
engine.EditLayer("é1", LayerOp.Rename, "Ünit");
Until("rename", s => s.Revision == revision + 7);
engine.EditLayer("é1", LayerOp.Lock);
Until("lock", s => s.Revision == revision + 8);
if (!engine.Clips().Contains("\t0\t1\t-\t100\t0.00\t0.00\tÜnit\n")) throw new Exception($"wrong header: {engine.Clips()}");
engine.EditTimeline("", TimelineOp.Marker, 2);
Until("marker", s => s.Revision == revision + 9);
engine.EditTimeline("", TimelineOp.In, 1);
Until("in point", s => s.Revision == revision + 10);
if (engine.Marks() != "1.000\t\t2.000") throw new Exception($"wrong marks: {engine.Marks()}");
engine.EditLayer("é1", LayerOp.Unlock);
Until("unlock", s => s.Revision == revision + 11);
engine.EditTimeline("é1", TimelineOp.TransitionIn, 0, 0.5);
Until("transition", s => s.Revision == revision + 12);
// This layer has no media, so the engine refuses; the call and the clip line are what is checked here.
if (!engine.Clips().Contains("\t0.00\t0.00\tÜnit\n")) throw new Exception($"wrong clips: {engine.Clips()}");
engine.Save();
Until("save", s => s is { Saves: 1, Unsaved: 0 });
if (!File.ReadAllText(path).Contains("400px")) throw new Exception("the trim was not saved");
var copy = Path.ChangeExtension(path, ".copy.json");
engine.Save(copy);
Until("save as", s => s is { Saves: 2, Unsaved: 0 });
if (!File.Exists(copy)) throw new Exception("nothing saved under the new name");
File.Delete(copy);
File.Delete(path + ".bak");
File.Delete(path);
File.Delete(path);
Console.WriteLine("engine calls work from C#");
