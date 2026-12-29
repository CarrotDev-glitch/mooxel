using System.Globalization;
using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.Windows.Storage.Pickers;
using Windows.System;

namespace Mooxel;

public sealed partial class MainWindow : Window
{
    private readonly Engine engine = new();
    private WriteableBitmap? bitmap;
    private byte[] pixels = [];
    private ulong frame;
    private ulong message;
    // Set while the slider is moved by playback rather than by the user.
    private bool following;
    private ulong revision;
    private double duration;
    private Clip[] clips = [];
    // What to do once the save now under way has worked, and the count of saves when it was asked for.
    private (ulong Saves, Action Then)? afterSave;
    // A question is on screen; only one can be.
    private bool asking;
    private bool closing;
    private bool picking;
    private string? selected;
    // The clips there were when a duplicate was asked for, to select the new one.
    private HashSet<string>? beforeCopy;
    // What is being dragged, if something is: which clip, by what, where its edge or start is now, where the
    // pointer began and the clip as drawn.
    private (Clip Clip, Part Part, double Time, double From, Border Bar)? dragged;
    private enum Part { Left, Right, Body }
    private readonly Microsoft.UI.Xaml.Shapes.Rectangle playhead = new()
    {
        Width = 2,
        Fill = new SolidColorBrush(Microsoft.UI.Colors.OrangeRed),
        IsHitTestVisible = false,
    };
    private const double Lane = 28;
    // The strip above the lanes, where a click only moves the playhead.
    private const double Ruler = 16;
    // How near an edge the pointer must be to drag it.
    private const double Grip = 8;

    // How near a snap point an edge is drawn to it, in pixels.
    private const double Snap = 7;

    private sealed record Clip(string Id, int Lane, double Start, double End, double Low, double High, bool Trims,
        double[] Keys, bool Hidden, bool Locked, string Name)
    {
        public static Clip Parse(string line)
        {
            var p = line.Split('\t');
            double Number(int i) => double.Parse(p[i], CultureInfo.InvariantCulture);
            var keys = p[7].Split(',', StringSplitOptions.RemoveEmptyEntries)
                .Select(k => double.Parse(k, CultureInfo.InvariantCulture)).ToArray();
            return new Clip(p[0], int.Parse(p[1], CultureInfo.InvariantCulture), Number(2), Number(3), Number(4),
                Number(5), p[6] == "1", keys, p[8] == "1", p[9] == "1", p[10]);
        }
    }

    public MainWindow()
    {
        InitializeComponent();
        Title = "Mooxel";

        var space = new KeyboardAccelerator { Key = VirtualKey.Space };
        space.Invoked += (_, args) =>
        {
            args.Handled = true;
            engine.PlayPause();
        };
        Root.KeyboardAccelerators.Add(space);
        // `[` and `]` have no names among the virtual keys.
        Shortcut((VirtualKey)219, () => TrimSelected(Trim.Start));
        Shortcut((VirtualKey)221, () => TrimSelected(Trim.End));
        Shortcut(VirtualKey.S, () => engine.EditClip(selected ?? "", ClipOp.Split));
        Shortcut(VirtualKey.Delete, () => EditSelected(ClipOp.Delete));
        Shortcut(VirtualKey.Delete, () => EditSelected(ClipOp.RippleDelete), VirtualKeyModifiers.Shift);
        Shortcut(VirtualKey.D, () => EditSelected(ClipOp.Duplicate), VirtualKeyModifiers.Control);
        Shortcut(VirtualKey.Q, () => TrimSelected(Trim.RippleStart));
        Shortcut(VirtualKey.W, () => TrimSelected(Trim.RippleEnd));
        Shortcut(VirtualKey.Z, engine.Undo, VirtualKeyModifiers.Control);
        Shortcut(VirtualKey.Y, engine.Redo, VirtualKeyModifiers.Control);
        Shortcut(VirtualKey.Z, engine.Redo, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift);
        Shortcut(VirtualKey.Escape, () => Select(null));
        Shortcut(VirtualKey.E, () => TrimSelected(Trim.Roll));
        // `,` and `.`, one frame at a time.
        Shortcut((VirtualKey)188, () => TrimSelected(Trim.Slip, -1), VirtualKeyModifiers.Menu);
        Shortcut((VirtualKey)190, () => TrimSelected(Trim.Slip, 1), VirtualKeyModifiers.Menu);
        Shortcut((VirtualKey)188, () => TrimSelected(Trim.Slide, -1), VirtualKeyModifiers.Menu | VirtualKeyModifiers.Shift);
        Shortcut((VirtualKey)190, () => TrimSelected(Trim.Slide, 1), VirtualKeyModifiers.Menu | VirtualKeyModifiers.Shift);
        Shortcut(VirtualKey.S, () => Save(), VirtualKeyModifiers.Control);
        Shortcut(VirtualKey.S, () => Save(anew: true), VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift);
        AppWindow.Closing += (_, args) =>
        {
            if (!closing && engine.Status().Unsaved == 1)
            {
                args.Cancel = true;
                Keep(() =>
                {
                    closing = true;
                    Close();
                });
            }
        };
        Root.KeyboardAcceleratorPlacementMode = KeyboardAcceleratorPlacementMode.Hidden;

        CompositionTarget.Rendering += Refresh;
        Closed += (_, _) =>
        {
            CompositionTarget.Rendering -= Refresh;
            engine.Dispose();
        };

        var args = Environment.GetCommandLineArgs();
        if (args.Length > 1)
        {
            engine.Open(args[1]);
        }
    }

    private void Refresh(object? sender, object e)
    {
        var status = engine.Status();
        if (status.Frame != frame && Show(status))
        {
            frame = status.Frame;
        }
        if (status.Message != message)
        {
            message = status.Message;
            Note.Text = engine.Message();
        }

        // Not in the middle of a drag: the bar under the pointer must stay.
        if (status.Revision != revision && dragged is null)
        {
            revision = status.Revision;
            duration = status.Duration;
            clips = engine.Clips().Split('\n', StringSplitOptions.RemoveEmptyEntries).Select(Clip.Parse).ToArray();
            if (beforeCopy is not null && clips.FirstOrDefault(c => !beforeCopy.Contains(c.Id)) is { } copy)
            {
                selected = copy.Id;
                beforeCopy = null;
            }
            // A deleted clip cannot stay selected.
            if (!clips.Any(c => c.Id == selected))
            {
                selected = null;
            }
            DrawTimeline();
        }
        if (duration > 0)
        {
            Canvas.SetLeft(playhead, status.Time / duration * Timeline.ActualWidth);
        }

        if (afterSave is var (saves, then) && status.Saves != saves)
        {
            afterSave = null;
            // A save that failed leaves the edits unsaved, and says why in the note.
            if (status.Unsaved == 0)
            {
                then();
                return;
            }
        }
        var title = status.Unsaved == 1 ? "Mooxel (unsaved changes)" : "Mooxel";
        if (Title != title)
        {
            Title = title;
        }

        var ready = status.Duration > 0 && status.Busy == 0;
        SaveButton.IsEnabled = ready && (status.Unsaved == 1 || status.HasFile == 0);
        PlayButton.IsEnabled = ready;
        Position.IsEnabled = ready;
        OpenButton.IsEnabled = status.Busy == 0;
        OpenButton.Content = status.Busy == 0 ? "Open" : "Opening...";
        PlayButton.Content = status.Playing == 1 ? "Pause" : "Play";

        following = true;
        Position.Maximum = Math.Max(status.Duration, 0.001);
        Position.Value = status.Time;
        following = false;
        Clock.Text = $"{status.Time:0.00} / {status.Duration:0.00} s";
    }

    private bool Show(Status status)
    {
        int width = (int)status.Width, height = (int)status.Height;
        if (bitmap is null || bitmap.PixelWidth != width || bitmap.PixelHeight != height)
        {
            bitmap = new WriteableBitmap(width, height);
            pixels = new byte[width * height * 4];
            Preview.Source = bitmap;
        }
        // The size can change between the two calls. The next refresh gets it then.
        if (!engine.CopyFrame(pixels))
        {
            return false;
        }
        pixels.CopyTo(bitmap.PixelBuffer);
        bitmap.Invalidate();
        return true;
    }

    private void StageSizeChanged(object sender, SizeChangedEventArgs e)
    {
        var scale = Root.XamlRoot?.RasterizationScale ?? 1;
        engine.SetArea((uint)Math.Max(1, e.NewSize.Width * scale), (uint)Math.Max(1, e.NewSize.Height * scale));
    }

    private void Shortcut(VirtualKey key, Action action, VirtualKeyModifiers modifiers = VirtualKeyModifiers.None)
    {
        var accelerator = new KeyboardAccelerator { Key = key, Modifiers = modifiers };
        accelerator.Invoked += (_, args) =>
        {
            args.Handled = true;
            action();
        };
        Root.KeyboardAccelerators.Add(accelerator);
    }

    private void TrimSelected(Trim how, double frames = 0)
    {
        if (selected is null)
        {
            Note.Text = "Select a clip first.";
            return;
        }
        engine.TrimClip(selected, how, frames);
    }

    private void EditSelected(ClipOp how)
    {
        if (selected is null)
        {
            Note.Text = "Select a clip first.";
            return;
        }
        beforeCopy = how == ClipOp.Duplicate ? clips.Select(c => c.Id).ToHashSet() : null;
        engine.EditClip(selected, how);
    }

    private void Select(string? id)
    {
        if (id != selected)
        {
            selected = id;
            DrawTimeline();
        }
    }

    private void DrawTimeline()
    {
        Timeline.Children.Clear();
        DrawHeaders();
        Timeline.Height = Ruler + (clips.Length == 0 ? 0 : clips.Max(c => c.Lane) + 1) * Lane;
        if (duration <= 0)
        {
            return;
        }
        var scale = Timeline.ActualWidth / duration;
        // The lowest layer first, so that what is above is drawn over it.
        foreach (var clip in clips.Reverse())
        {
            var chosen = clip.Id == selected;
            var bar = new Border
            {
                Height = Lane - 4,
                CornerRadius = new CornerRadius(4),
                Background = new SolidColorBrush(chosen ? Microsoft.UI.Colors.RoyalBlue : Microsoft.UI.Colors.SteelBlue),
                // The frame marks the selected clip; its thick sides are the handles.
                BorderBrush = new SolidColorBrush(Microsoft.UI.Colors.DeepSkyBlue),
                BorderThickness = chosen ? new Thickness(4, 2, 4, 2) : new Thickness(0),
                Opacity = clip.Hidden ? 0.4 : 1,
                Child = new TextBlock { Text = clip.Name, FontSize = 12, Margin = new Thickness(6, 1, 6, 0) },
                Tag = clip,
            };
            Place(bar, clip.Start, clip.End);
            Canvas.SetTop(bar, Ruler + clip.Lane * Lane + 2);
            Timeline.Children.Add(bar);
        }
        playhead.Height = Timeline.Height;
        Timeline.Children.Add(playhead);
    }

    /// <summary>One header for each lane, from the top clip of its track.</summary>
    private void DrawHeaders()
    {
        Headers.Children.Clear();
        Headers.Height = Ruler + (clips.Length == 0 ? 0 : clips.Max(c => c.Lane) + 1) * Lane;
        foreach (var clip in clips.DistinctBy(c => c.Lane))
        {
            var row = new StackPanel { Orientation = Orientation.Horizontal, Height = Lane - 4 };
            var name = new TextBlock
            {
                Text = clip.Name,
                Width = 92,
                FontSize = 12,
                Padding = new Thickness(6, 3, 4, 0),
                TextTrimming = TextTrimming.CharacterEllipsis,
                Opacity = clip.Hidden ? 0.4 : 1,
            };
            ToolTipService.SetToolTip(name, "Double-click to rename");
            name.DoubleTapped += (_, _) => Rename(clip);
            row.Children.Add(name);
            // Glyphs of Segoe Fluent Icons: eye or crossed eye, closed or open lock, up, down.
            Add(clip.Hidden ? "\uED1A" : "\uE7B3", clip.Hidden ? "Show" : "Hide", clip.Hidden ? LayerOp.Show : LayerOp.Hide);
            Add(clip.Locked ? "\uE72E" : "\uE785", clip.Locked ? "Unlock" : "Lock", clip.Locked ? LayerOp.Unlock : LayerOp.Lock);
            Add("\uE70E", "Move up", LayerOp.Up);
            Add("\uE70D", "Move down", LayerOp.Down);
            Canvas.SetTop(row, Ruler + clip.Lane * Lane + 2);
            Headers.Children.Add(row);

            void Add(string glyph, string tip, LayerOp how)
            {
                var button = new Button
                {
                    Content = new FontIcon { Glyph = glyph, FontSize = 11 },
                    Width = 30,
                    Height = Lane - 4,
                    MinWidth = 0,
                    MinHeight = 0,
                    Padding = new Thickness(0),
                    IsTabStop = false,
                    AllowFocusOnInteraction = false,
                };
                ToolTipService.SetToolTip(button, tip);
                button.Click += (_, _) => engine.EditLayer(clip.Id, how);
                row.Children.Add(button);
            }
        }
    }

    private async void Rename(Clip clip)
    {
        if (asking)
        {
            return;
        }
        asking = true;
        try
        {
            var box = new TextBox { Text = clip.Name };
            box.SelectAll();
            var question = new ContentDialog
            {
                XamlRoot = Root.XamlRoot,
                Title = "Rename layer",
                Content = box,
                PrimaryButtonText = "Rename",
                CloseButtonText = "Cancel",
                DefaultButton = ContentDialogButton.Primary,
            };
            if (await question.ShowAsync() == ContentDialogResult.Primary && box.Text != clip.Name)
            {
                engine.EditLayer(clip.Id, LayerOp.Rename, box.Text);
            }
        }
        catch (Exception error)
        {
            Note.Text = error.Message;
        }
        finally
        {
            asking = false;
        }
    }

    private void Place(Border bar, double start, double end)
    {
        var scale = Timeline.ActualWidth / duration;
        Canvas.SetLeft(bar, start * scale);
        bar.Width = Math.Max(2, (Math.Min(end, duration) - start) * scale);
    }

    private void TimelineSizeChanged(object sender, SizeChangedEventArgs e) => DrawTimeline();

    private double TimeAt(double x) => Math.Clamp(x / Timeline.ActualWidth, 0, 1) * duration;

    private Clip? ClipAt(Windows.Foundation.Point at)
    {
        var lane = (int)Math.Floor((at.Y - Ruler) / Lane);
        var scale = Timeline.ActualWidth / duration;
        bool Under(Clip c) =>
            c.Lane == lane && at.X >= c.Start * scale && at.X <= Math.Max(c.End * scale, c.Start * scale + 2);
        if (at.Y < Ruler)
        {
            return null;
        }
        // Where two overlap, the selected one, so that it can still be taken hold of.
        return clips.FirstOrDefault(c => c.Id == selected && Under(c)) ?? clips.FirstOrDefault(Under);
    }

    private void TimelinePressed(object sender, PointerRoutedEventArgs e)
    {
        var point = e.GetCurrentPoint(Timeline);
        if (duration <= 0 || Timeline.ActualWidth <= 0 || !point.Properties.IsLeftButtonPressed)
        {
            return;
        }
        var clip = ClipAt(point.Position);
        // Moving the playhead keeps the selection. Escape clears it.
        if (clip is not null)
        {
            Select(clip.Id);
        }
        if (clip is null)
        {
            Timeline.CapturePointer(e.Pointer);
            engine.Seek(TimeAt(point.Position.X));
            return;
        }
        if (!clip.Trims || clip.Locked || !Timeline.CapturePointer(e.Pointer))
        {
            return;
        }
        var scale = Timeline.ActualWidth / duration;
        // On a narrow clip each handle takes at most a third, so that both stay in reach.
        var grip = Math.Min(Grip, (clip.End - clip.Start) * scale / 3);
        var part = point.Position.X - clip.Start * scale <= grip ? Part.Left
            : clip.End * scale - point.Position.X <= grip ? Part.Right
            : Part.Body;
        var bar = Timeline.Children.OfType<Border>().First(b => ((Clip)b.Tag).Id == clip.Id);
        dragged = (clip, part, part == Part.Right ? clip.End : clip.Start, point.Position.X, bar);
    }

    /// <summary>Where `time` snaps: to the playhead, a keyframe or another clip's edge if one is near, else to a
    /// whole frame.</summary>
    private (double Time, double Off, bool Hit) Snapped(double time, Clip dragging)
    {
        var scale = Timeline.ActualWidth / duration;
        var targets = clips.Where(c => c.Id != dragging.Id && c.Trims)
            .SelectMany(c => new[] { c.Start, c.End })
            .Concat(clips.SelectMany(c => c.Keys))
            .Append(engine.Status().Time);
        var near = targets.Select(t => (Time: t, Off: Math.Abs(t - time) * scale))
            .Where(t => t.Off <= Snap)
            .OrderBy(t => t.Off)
            .ToArray();
        return near.Length > 0 ? (near[0].Time, near[0].Off, true) : (Math.Round(time * 30) / 30, 0, false);
    }

    private void TimelineMoved(object sender, PointerRoutedEventArgs e)
    {
        var point = e.GetCurrentPoint(Timeline);
        if (duration <= 0 || !point.Properties.IsLeftButtonPressed || Timeline.ActualWidth <= 0)
        {
            return;
        }
        if (dragged is var (clip, part, _, from, bar))
        {
            var moved = point.Position.X - from;
            // A click that trembles is not a drag.
            if (Math.Abs(moved) <= 2)
            {
                moved = 0;
            }
            var by = moved / Timeline.ActualWidth * duration;
            // Alt drags freely.
            var free = e.KeyModifiers.HasFlag(VirtualKeyModifiers.Menu);
            // The engine holds everything to the same limits when it is dropped.
            const double shortest = 0.04;
            double time;
            if (moved == 0)
            {
                time = part == Part.Right ? clip.End : clip.Start;
                Place(bar, clip.Start, clip.End);
            }
            else if (part == Part.Body)
            {
                var length = clip.End - clip.Start;
                time = clip.Start + by;
                if (!free)
                {
                    var start = Snapped(time, clip);
                    var end = Snapped(time + length, clip);
                    time = end.Hit && (!start.Hit || end.Off < start.Off) ? end.Time - length : start.Time;
                }
                var others = clips.Where(c => c.Lane == clip.Lane && c.Id != clip.Id && c.Trims).ToArray();
                var low = others.Where(c => c.End <= clip.Start + 0.001).Select(c => c.End).Append(0).Max();
                var high = others.Where(c => c.Start >= clip.End - 0.001).Select(c => c.Start).Append(duration).Min();
                time = Math.Max(low, Math.Min(time, high - length));
                Place(bar, time, time + length);
            }
            else
            {
                var left = part == Part.Left;
                time = (left ? clip.Start : clip.End) + by;
                time = free ? time : Snapped(time, clip).Time;
                time = left
                    ? Math.Max(clip.Low, Math.Min(time, clip.End - shortest))
                    : Math.Min(clip.High, Math.Max(time, clip.Start + shortest));
                Place(bar, left ? time : clip.Start, left ? clip.End : time);
            }
            dragged = (clip, part, time, from, bar);
        }
        else if (Timeline.PointerCaptures?.Count > 0)
        {
            // Scrubbing, which began on an empty part.
            engine.Seek(TimeAt(point.Position.X));
        }
    }

    private void TimelineReleased(object sender, PointerRoutedEventArgs e)
    {
        if (dragged is var (clip, part, time, _, _))
        {
            dragged = null;
            if (time != (part == Part.Right ? clip.End : clip.Start))
            {
                var how = part == Part.Left ? Trim.DragStart : part == Part.Right ? Trim.DragEnd : Trim.Move;
                engine.TrimClip(clip.Id, how, time);
            }
        }
        Timeline.ReleasePointerCaptures();
    }

    private void TimelineCaptureLost(object sender, PointerRoutedEventArgs e)
    {
        // The drag was taken away: put the bar back.
        if (dragged is not null)
        {
            dragged = null;
            DrawTimeline();
        }
    }

    private void PlayClicked(object sender, RoutedEventArgs e) => engine.PlayPause();

    private void PositionChanged(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (!following)
        {
            engine.Seek(e.NewValue);
        }
    }

    private void SaveClicked(object sender, RoutedEventArgs e) => Save();

    /// <summary>Saves to the project's file, or asks for one; `then` runs only if the save works.</summary>
    private async void Save(Action? then = null, bool anew = false)
    {
        var status = engine.Status();
        if (status.Duration <= 0 || status.Busy == 1 || picking)
        {
            return;
        }
        string? path = null;
        if (anew || status.HasFile == 0)
        {
            picking = true;
            try
            {
                var picker = new FileSavePicker(AppWindow.Id) { SuggestedFileName = "Project" };
                picker.FileTypeChoices.Add("Mooxel project", new List<string> { ".json" });
                path = (await picker.PickSaveFileAsync())?.Path;
            }
            catch (Exception error)
            {
                Note.Text = error.Message;
            }
            finally
            {
                picking = false;
            }
            if (path is null)
            {
                return;
            }
        }
        if (then is not null)
        {
            afterSave = (engine.Status().Saves, then);
        }
        engine.Save(path);
    }

    /// <summary>Runs `then`, which would lose the edits, after asking what to do with them if there are any.</summary>
    private async void Keep(Action then)
    {
        if (engine.Status().Unsaved == 0)
        {
            then();
            return;
        }
        if (asking)
        {
            return;
        }
        asking = true;
        try
        {
            var question = new ContentDialog
            {
                XamlRoot = Root.XamlRoot,
                Title = "Save your changes?",
                Content = "They are lost if you do not.",
                PrimaryButtonText = "Save",
                SecondaryButtonText = "Don't save",
                CloseButtonText = "Cancel",
                DefaultButton = ContentDialogButton.Primary,
            };
            var answer = await question.ShowAsync();
            if (answer == ContentDialogResult.Primary)
            {
                Save(then);
            }
            else if (answer == ContentDialogResult.Secondary)
            {
                then();
            }
        }
        catch (Exception error)
        {
            Note.Text = error.Message;
        }
        finally
        {
            asking = false;
        }
    }

    private void OpenClicked(object sender, RoutedEventArgs e) => Keep(PickAndOpen);

    private async void PickAndOpen()
    {
        try
        {
            var picker = new FileOpenPicker(AppWindow.Id);
            foreach (var type in new[] { ".json", ".mp4", ".webm", ".mov" })
            {
                picker.FileTypeFilter.Add(type);
            }
            var file = await picker.PickSingleFileAsync();
            if (file is not null)
            {
                engine.Open(file.Path);
            }
        }
        catch (Exception error)
        {
            Note.Text = error.Message;
        }
    }
}
