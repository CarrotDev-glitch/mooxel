// The timeline: zoom, scroll, ruler, markers, keys, and everything the pointer does on it.
using System.Diagnostics;
using System.Globalization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.System;

namespace Mooxel;

public sealed partial class MainWindow
{
    private const double Frame = 1.0 / 30;

    private enum Drag { Scrub, Box, Clip, Left, Right, Key, Volume }

    private sealed class Gesture
    {
        public required Drag Kind;
        public Clip? Clip;
        public Windows.Foundation.Point From;
        /// <summary>The new start, end, key time or volume.</summary>
        public double Value;
        public bool Moved;
        public Rectangle? Box;
    }

    private Gesture? gesture;
    private readonly HashSet<string> picked = new();
    private (string Id, double Time)? chosenKey;
    private double zoom = 1;
    private double scroll;
    private bool scrolling;
    private double? markIn, markOut;
    private double[] markers = Array.Empty<double>();
    private int shuttle;
    private double shuttleTime;
    private readonly Stopwatch shuttleClock = new();

    private double Scale => Timeline.ActualWidth / duration * zoom;
    private double X(double time) => (time - scroll) * Scale;
    private double Span => duration / zoom;
    private string Picked() => string.Join("\n", picked);
    private bool Snapping => SnapButton.IsChecked == true;

    private void ReadMarks()
    {
        var p = engine.Marks().Split('\t');
        double? One(string s) => s.Length == 0 ? null : double.Parse(s, CultureInfo.InvariantCulture);
        markIn = p.Length > 0 ? One(p[0]) : null;
        markOut = p.Length > 1 ? One(p[1]) : null;
        markers = p.Length > 2
            ? p[2].Split(',', StringSplitOptions.RemoveEmptyEntries).Select(t => double.Parse(t, CultureInfo.InvariantCulture)).ToArray()
            : Array.Empty<double>();
    }

    private void SetScroll()
    {
        scroll = Math.Clamp(scroll, 0, Math.Max(0, duration - Span));
        scrolling = true;
        Scroll.Maximum = Math.Max(0, duration - Span);
        Scroll.ViewportSize = Span;
        Scroll.SmallChange = Span / 20;
        Scroll.LargeChange = Span;
        Scroll.Value = scroll;
        scrolling = false;
    }

    private void ScrollChanged(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (!scrolling)
        {
            scroll = e.NewValue;
            DrawTimeline();
        }
    }

    /// <summary>Zooms so that `anchor` stays where it is.</summary>
    private void Zoom(double factor, double anchor)
    {
        if (duration <= 0 || Timeline.ActualWidth <= 0 || gesture is not null)
        {
            return;
        }
        var at = X(anchor);
        // At most 12 pixels for each frame.
        var most = Math.Max(1, 12 * duration / Frame / Timeline.ActualWidth);
        zoom = Math.Clamp(zoom * factor, 1, most);
        scroll = anchor - at / Scale;
        DrawTimeline();
    }

    private void TimelineWheel(object sender, PointerRoutedEventArgs e)
    {
        var point = e.GetCurrentPoint(Timeline);
        var turn = point.Properties.MouseWheelDelta / 120.0;
        if (e.KeyModifiers.HasFlag(VirtualKeyModifiers.Control))
        {
            Zoom(Math.Pow(1.25, turn), TimeAt(point.Position.X));
        }
        else if (gesture is null && (e.KeyModifiers.HasFlag(VirtualKeyModifiers.Shift) || point.Properties.IsHorizontalMouseWheel))
        {
            scroll += (point.Properties.IsHorizontalMouseWheel ? turn : -turn) * Span / 10;
            DrawTimeline();
        }
        else
        {
            return;
        }
        e.Handled = true;
    }

    /// <summary>Keeps a moving playhead in view, a page at a time.</summary>
    private void Follow(double time, bool moving)
    {
        if (moving && gesture is null && zoom > 1 && (time < scroll || time > scroll + Span))
        {
            scroll = time;
            DrawTimeline();
        }
    }

    private void SeekTo(double time)
    {
        engine.Seek(Math.Clamp(time, 0, duration));
        if (zoom > 1 && (time < scroll || time > scroll + Span))
        {
            scroll = time - Span / 2;
            DrawTimeline();
        }
    }

    private void Step(int frames) => SeekTo(Math.Round(engine.Status().Time / Frame + frames) * Frame);

    private void StopShuttle()
    {
        shuttle = 0;
        shuttleClock.Reset();
    }

    /// <summary>J and L: each press goes faster, up to eight times. Once forward is plain playing.</summary>
    private void StartShuttle(int way)
    {
        var playing = engine.Status().Playing == 1;
        if (shuttle == 0 && way > 0 && !playing)
        {
            engine.PlayPause();
            return;
        }
        var speed = Math.Sign(shuttle) == way ? Math.Min(Math.Abs(shuttle) * 2, 8) : way > 0 ? 2 : 1;
        if (playing)
        {
            engine.PlayPause();
        }
        shuttle = way * speed;
        shuttleTime = engine.Status().Time;
        shuttleClock.Restart();
        Note.Text = $"{(way < 0 ? "Back" : "Forward")} {speed}x";
    }

    private void Shuttle(double now)
    {
        if (shuttle == 0)
        {
            return;
        }
        shuttleTime = Math.Clamp(shuttleTime + shuttle * Math.Min(shuttleClock.Elapsed.TotalSeconds, 0.1), 0, duration);
        shuttleClock.Restart();
        engine.Seek(shuttleTime);
        if (shuttleTime <= 0 || shuttleTime >= duration)
        {
            StopShuttle();
        }
    }

    private void JumpPoint(int way)
    {
        var now = engine.Status().Time;
        var points = clips.SelectMany(c => new[] { c.Start, c.End }).Concat(markers).Append(0).Append(duration);
        var next = way > 0
            ? points.Where(p => p > now + 0.004).DefaultIfEmpty(duration).Min()
            : points.Where(p => p < now - 0.004).DefaultIfEmpty(0).Max();
        SeekTo(next);
    }

    private void TimelineShortcuts()
    {
        var alt = VirtualKeyModifiers.Menu;
        var shift = VirtualKeyModifiers.Shift;
        var ctrl = VirtualKeyModifiers.Control;
        Shortcut(VirtualKey.Left, () => Step(-1));
        Shortcut(VirtualKey.Right, () => Step(1));
        Shortcut(VirtualKey.Left, () => Step(-10), shift);
        Shortcut(VirtualKey.Right, () => Step(10), shift);
        Shortcut(VirtualKey.Home, () => SeekTo(0));
        Shortcut(VirtualKey.End, () => SeekTo(duration));
        Shortcut(VirtualKey.PageUp, () => JumpPoint(-1));
        Shortcut(VirtualKey.PageDown, () => JumpPoint(1));
        Shortcut(VirtualKey.J, () => StartShuttle(-1));
        Shortcut(VirtualKey.K, () =>
        {
            StopShuttle();
            if (engine.Status().Playing == 1)
            {
                engine.PlayPause();
            }
        });
        Shortcut(VirtualKey.L, () => StartShuttle(1));
        Shortcut(VirtualKey.M, () => engine.EditTimeline("", TimelineOp.Marker, engine.Status().Time));
        Shortcut(VirtualKey.I, () => engine.EditTimeline("", TimelineOp.In, engine.Status().Time));
        Shortcut(VirtualKey.O, () => engine.EditTimeline("", TimelineOp.Out, engine.Status().Time));
        Shortcut(VirtualKey.X, () => engine.EditTimeline("", TimelineOp.ClearInOut), alt);
        Shortcut(VirtualKey.N, () => SnapButton.IsChecked = !Snapping);
        Shortcut((VirtualKey)187, () => Zoom(1.5, engine.Status().Time));
        Shortcut((VirtualKey)189, () => Zoom(1 / 1.5, engine.Status().Time));
        Shortcut(VirtualKey.Z, () => Zoom(0, 0), shift);
        Shortcut(VirtualKey.A, () =>
        {
            picked.UnionWith(clips.Where(c => c.Id != "el-bg" && c.Trims).Select(c => c.Id));
            selected ??= picked.FirstOrDefault();
            DrawTimeline();
        }, ctrl);
        // Ten frames of slip or slide.
        Shortcut((VirtualKey)188, () => TrimSelected(Trim.Slip, -10), alt | ctrl);
        Shortcut((VirtualKey)190, () => TrimSelected(Trim.Slip, 10), alt | ctrl);
        Shortcut((VirtualKey)188, () => TrimSelected(Trim.Slide, -10), alt | ctrl | shift);
        Shortcut((VirtualKey)190, () => TrimSelected(Trim.Slide, 10), alt | ctrl | shift);
    }

    private void Stroke(double x1, double x2, double y, double thickness, Windows.UI.Color colour) =>
        Timeline.Children.Add(new Line
        {
            X1 = x1, X2 = x2, Y1 = y, Y2 = y, StrokeThickness = thickness,
            Stroke = new SolidColorBrush(colour), IsHitTestVisible = false,
        });

    private void Diamond(double x, double y, Windows.UI.Color colour) =>
        Timeline.Children.Add(new Polygon
        {
            Points = new PointCollection { new(x - 4, y), new(x, y - 4), new(x + 4, y), new(x, y + 4) },
            Fill = new SolidColorBrush(colour), IsHitTestVisible = false,
        });

    private static double VolumeY(Clip clip, double percent) => Ruler + clip.Lane * Lane + 4 + (1 - percent / 100) * (Lane - 8);

    private void DrawRuler()
    {
        double[] steps = { Frame, 0.1, 0.2, 0.5, 1, 2, 5, 10, 30, 60, 120 };
        var step = steps.FirstOrDefault(s => s * Scale >= 70, 120);
        if (markIn is not null || markOut is not null)
        {
            var from = markIn ?? 0;
            var band = new Rectangle
            {
                Width = Math.Max(0, ((markOut ?? duration) - from) * Scale),
                Height = Ruler,
                Fill = new SolidColorBrush(Windows.UI.Color.FromArgb(90, 255, 200, 0)),
            };
            Canvas.SetLeft(band, X(from));
            Timeline.Children.Add(band);
        }
        for (var i = (long)Math.Floor(scroll / step); i * step <= Math.Min(duration, scroll + Span); i++)
        {
            var time = i * step;
            var label = new TextBlock
            {
                Text = step < 1 ? $"| {time:0.00}" : $"| {(int)time / 60}:{(int)time % 60:00}",
                FontSize = 10,
                Opacity = 0.6,
            };
            Canvas.SetLeft(label, X(time));
            Timeline.Children.Add(label);
        }
        foreach (var marker in markers)
        {
            Diamond(X(marker), Ruler - 5, Microsoft.UI.Colors.LimeGreen);
        }
    }

    private void TimelinePressed(object sender, PointerRoutedEventArgs e)
    {
        var point = e.GetCurrentPoint(Timeline);
        if (duration <= 0 || Timeline.ActualWidth <= 0 || !point.Properties.IsLeftButtonPressed)
        {
            return;
        }
        StopShuttle();
        var at = point.Position;
        var ctrl = e.KeyModifiers.HasFlag(VirtualKeyModifiers.Control);
        var shift = e.KeyModifiers.HasFlag(VirtualKeyModifiers.Shift);
        if (at.Y < Ruler)
        {
            var marker = markers.Where(t => Math.Abs(X(t) - at.X) <= 5).Cast<double?>().FirstOrDefault();
            if (marker is double m)
            {
                // Shift or Alt click removes a marker.
                if (shift || e.KeyModifiers.HasFlag(VirtualKeyModifiers.Menu))
                {
                    engine.EditTimeline("", TimelineOp.Marker, m);
                }
                else
                {
                    SeekTo(m);
                }
                return;
            }
            if (Timeline.CapturePointer(e.Pointer))
            {
                gesture = new Gesture { Kind = Drag.Scrub, From = at };
                engine.Seek(TimeAt(at.X));
            }
            return;
        }
        var clip = ClipAt(at);
        if (!Timeline.CapturePointer(e.Pointer))
        {
            return;
        }
        if (clip is null)
        {
            gesture = new Gesture { Kind = Drag.Box, From = at };
            return;
        }
        if (ctrl && shift && clip.Kind == "a")
        {
            // This sound clip and the earlier ones on its track.
            Select(clip.Id);
            picked.UnionWith(clips.Where(c => c.Lane == clip.Lane && c.Start <= clip.Start).Select(c => c.Id));
            DrawTimeline();
            return;
        }
        if (ctrl)
        {
            if (!picked.Remove(clip.Id))
            {
                picked.Add(clip.Id);
                selected = clip.Id;
            }
            else if (selected == clip.Id)
            {
                selected = picked.FirstOrDefault();
            }
            DrawTimeline();
            return;
        }
        // Pressing one of several selected clips keeps them, so that they can be moved together.
        if (!picked.Contains(clip.Id))
        {
            Select(clip.Id);
        }
        else
        {
            selected = clip.Id;
        }
        chosenKey = null;
        var top = Ruler + clip.Lane * Lane + 2;
        var key = clip.Keys.Where(t => Math.Abs(X(t) - at.X) <= 5 && at.Y >= top + Lane - 14)
            .Cast<double?>().FirstOrDefault();
        var grip = Math.Min(Grip, (clip.End - clip.Start) * Scale / 3);
        Drag kind;
        double value;
        if (key is double k)
        {
            (kind, value, chosenKey) = (Drag.Key, k, (clip.Id, k));
        }
        else if (at.X - X(clip.Start) <= grip)
        {
            (kind, value) = (Drag.Left, clip.Start);
        }
        else if (X(clip.End) - at.X <= grip)
        {
            (kind, value) = (Drag.Right, clip.End);
        }
        // The volume line answers only very close to it.
        else if (clip.Kind == "a" && Math.Abs(at.Y - VolumeY(clip, clip.Volume)) <= 3)
        {
            (kind, value) = (Drag.Volume, clip.Volume);
        }
        else
        {
            (kind, value) = (Drag.Clip, clip.Start);
        }
        DrawTimeline();
        if (!clip.Locked && (clip.Trims || kind is Drag.Key or Drag.Volume))
        {
            gesture = new Gesture { Kind = kind, Clip = clip, From = at, Value = value };
        }
    }

    /// <summary>Where `time` snaps: to the playhead, a marker, a keyframe or another clip's edge if one is near,
    /// else to a whole frame.</summary>
    private (double Time, double Off, bool Hit) Snapped(double time, ICollection<string> moving)
    {
        var targets = clips.Where(c => !moving.Contains(c.Id) && c.Trims)
            .SelectMany(c => new[] { c.Start, c.End })
            .Concat(clips.SelectMany(c => c.Keys))
            .Concat(markers)
            .Concat(new[] { markIn, markOut }.OfType<double>())
            .Append(engine.Status().Time);
        var near = targets.Select(t => (Time: t, Off: Math.Abs(t - time) * Scale))
            .Where(t => t.Off <= Snap)
            .OrderBy(t => t.Off)
            .ToArray();
        return near.Length > 0 ? (near[0].Time, near[0].Off, true) : (Math.Round(time / Frame) * Frame, 0, false);
    }

    private IEnumerable<Border> Bars() => Timeline.Children.OfType<Border>();

    private void TimelineMoved(object sender, PointerRoutedEventArgs e)
    {
        var point = e.GetCurrentPoint(Timeline);
        if (gesture is not { } g || !point.Properties.IsLeftButtonPressed)
        {
            return;
        }
        var at = point.Position;
        // A click that trembles is not a drag.
        g.Moved |= Math.Abs(at.X - g.From.X) > 2 || Math.Abs(at.Y - g.From.Y) > 2;
        if (g.Kind == Drag.Scrub)
        {
            engine.Seek(TimeAt(at.X));
            return;
        }
        if (!g.Moved)
        {
            return;
        }
        if (g.Kind == Drag.Box)
        {
            if (g.Box is null)
            {
                g.Box = new Rectangle { Stroke = new SolidColorBrush(Microsoft.UI.Colors.White), StrokeThickness = 1 };
                Timeline.Children.Add(g.Box);
            }
            Canvas.SetLeft(g.Box, Math.Min(at.X, g.From.X));
            Canvas.SetTop(g.Box, Math.Min(at.Y, g.From.Y));
            g.Box.Width = Math.Abs(at.X - g.From.X);
            g.Box.Height = Math.Abs(at.Y - g.From.Y);
            return;
        }
        var clip = g.Clip!;
        var by = (at.X - g.From.X) / Scale;
        // The snap button turns snapping on or off; Alt does the opposite while held.
        var free = e.KeyModifiers.HasFlag(VirtualKeyModifiers.Menu) == Snapping;
        const double shortest = 0.04;
        if (g.Kind == Drag.Volume)
        {
            var percent = Math.Clamp(clip.Volume - (at.Y - g.From.Y) / (Lane - 8) * 100, 0, 100);
            g.Value = Math.Round(percent);
            Note.Text = g.Value == 0 ? "Volume: silent" : $"Volume: {20 * Math.Log10(g.Value / 100):0.0} dB";
        }
        else if (g.Kind == Drag.Key)
        {
            var time = Math.Clamp(Math.Round((chosenKey!.Value.Time + by) / Frame) * Frame, 0, duration);
            g.Value = time;
            Note.Text = $"Keyframe at {time:0.00} s";
        }
        else if (g.Kind == Drag.Clip)
        {
            var moving = picked.Contains(clip.Id) ? (ICollection<string>)picked : new[] { clip.Id };
            var length = clip.End - clip.Start;
            var time = clip.Start + by;
            if (!free)
            {
                var start = Snapped(time, moving);
                var end = Snapped(time + length, moving);
                time = end.Hit && (!start.Hit || end.Off < start.Off) ? end.Time - length : start.Time;
            }
            // The engine holds everything to the same limits when it is dropped.
            var low = double.NegativeInfinity;
            var high = double.PositiveInfinity;
            foreach (var one in clips.Where(c => moving.Contains(c.Id)))
            {
                var others = clips.Where(c => c.Lane == one.Lane && !moving.Contains(c.Id) && c.Trims).ToArray();
                low = Math.Max(low, others.Where(c => c.End <= one.Start + 0.001).Select(c => c.End).Append(0).Max() - one.Start);
                high = Math.Min(high, others.Where(c => c.Start >= one.End - 0.001).Select(c => c.Start).Append(duration).Min() - one.End);
            }
            var delta = Math.Max(low, Math.Min(time - clip.Start, high));
            g.Value = clip.Start + delta;
            foreach (var bar in Bars().Where(b => moving.Contains(((Clip)b.Tag).Id)))
            {
                var one = (Clip)bar.Tag;
                Place(bar, one.Start + delta, one.End + delta);
            }
        }
        else
        {
            var left = g.Kind == Drag.Left;
            var time = (left ? clip.Start : clip.End) + by;
            time = free ? time : Snapped(time, new[] { clip.Id }).Time;
            time = left
                ? Math.Max(clip.Low, Math.Min(time, clip.End - shortest))
                : Math.Min(clip.High, Math.Max(time, clip.Start + shortest));
            g.Value = time;
            var bar = Bars().First(b => ((Clip)b.Tag).Id == clip.Id);
            Place(bar, left ? time : clip.Start, left ? clip.End : time);
        }
    }

    private void TimelineReleased(object sender, PointerRoutedEventArgs e)
    {
        var g = gesture;
        gesture = null;
        Timeline.ReleasePointerCaptures();
        if (g is null || g.Kind == Drag.Scrub)
        {
            return;
        }
        var at = e.GetCurrentPoint(Timeline).Position;
        if (g.Kind == Drag.Box)
        {
            if (!g.Moved)
            {
                engine.Seek(TimeAt(at.X));
                return;
            }
            var (left, right) = (TimeAt(Math.Min(at.X, g.From.X)), TimeAt(Math.Max(at.X, g.From.X)));
            var (top, bottom) = (Math.Min(at.Y, g.From.Y), Math.Max(at.Y, g.From.Y));
            if (!e.KeyModifiers.HasFlag(VirtualKeyModifiers.Control))
            {
                picked.Clear();
            }
            picked.UnionWith(clips.Where(c => c.Id != "el-bg" && c.Trims && c.Start < right && c.End > left
                && Ruler + c.Lane * Lane < bottom && Ruler + (c.Lane + 1) * Lane > top).Select(c => c.Id));
            selected = picked.FirstOrDefault();
            chosenKey = null;
            DrawTimeline();
            return;
        }
        var clip = g.Clip!;
        if (!g.Moved)
        {
            // A plain click on one of several selected clips selects it alone.
            if (g.Kind == Drag.Clip && picked.Count > 1)
            {
                Select(clip.Id);
            }
            return;
        }
        switch (g.Kind)
        {
            case Drag.Volume:
                engine.EditTimeline(clip.Id, TimelineOp.Volume, g.Value);
                break;
            case Drag.Key when chosenKey is var (id, from):
                engine.EditTimeline(id, TimelineOp.MoveKeys, from, g.Value);
                break;
            case Drag.Clip when picked.Count > 1 && picked.Contains(clip.Id):
                engine.EditTimeline(Picked(), TimelineOp.MoveClips, g.Value - clip.Start);
                break;
            case Drag.Clip:
                engine.TrimClip(clip.Id, Trim.Move, g.Value);
                break;
            default:
                engine.TrimClip(clip.Id, g.Kind == Drag.Left ? Trim.DragStart : Trim.DragEnd, g.Value);
                break;
        }
        // A refused edit changes nothing, so the bars are put back here.
        DrawTimeline();
    }

    private void TimelineCaptureLost(object sender, PointerRoutedEventArgs e)
    {
        // The drag was taken away: put the bars back.
        if (gesture is not null)
        {
            gesture = null;
            DrawTimeline();
        }
    }
}
