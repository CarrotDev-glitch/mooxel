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
    // The edge being dragged, if one is: which clip, which side, where it is now and the clip as drawn.
    private (Clip Clip, bool Left, double Time, Border Bar)? dragged;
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

    private sealed record Clip(string Id, double Start, double End, double Low, double High, bool Trims, string Name)
    {
        public static Clip Parse(string line)
        {
            var p = line.Split('\t');
            double Number(int i) => double.Parse(p[i], CultureInfo.InvariantCulture);
            return new Clip(p[0], Number(1), Number(2), Number(3), Number(4), p[5] == "1", p[6]);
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
        Shortcut(VirtualKey.Q, () => TrimSelected(Trim.RippleStart));
        Shortcut(VirtualKey.W, () => TrimSelected(Trim.RippleEnd));
        Shortcut(VirtualKey.Z, engine.Undo, VirtualKeyModifiers.Control);
        Shortcut(VirtualKey.Y, engine.Redo, VirtualKeyModifiers.Control);
        Shortcut(VirtualKey.Z, engine.Redo, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift);
        Shortcut(VirtualKey.Escape, () => Select(null));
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

    private void TrimSelected(Trim how)
    {
        if (selected is null)
        {
            Note.Text = "Select a clip first.";
            return;
        }
        engine.TrimClip(selected, how);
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
        Timeline.Height = Ruler + clips.Length * Lane;
        if (duration <= 0)
        {
            return;
        }
        var scale = Timeline.ActualWidth / duration;
        for (var i = 0; i < clips.Length; i++)
        {
            var clip = clips[i];
            var chosen = clip.Id == selected;
            var bar = new Border
            {
                Height = Lane - 4,
                CornerRadius = new CornerRadius(4),
                Background = new SolidColorBrush(chosen ? Microsoft.UI.Colors.RoyalBlue : Microsoft.UI.Colors.SteelBlue),
                // The frame marks the selected clip; its thick sides are the handles.
                BorderBrush = new SolidColorBrush(Microsoft.UI.Colors.DeepSkyBlue),
                BorderThickness = chosen ? new Thickness(4, 2, 4, 2) : new Thickness(0),
                Child = new TextBlock { Text = clip.Name, FontSize = 12, Margin = new Thickness(6, 1, 6, 0) },
                Tag = clip,
            };
            Place(bar, clip.Start, clip.End);
            Canvas.SetTop(bar, Ruler + i * Lane + 2);
            Timeline.Children.Add(bar);
        }
        playhead.Height = Timeline.Height;
        Timeline.Children.Add(playhead);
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
        if (at.Y < Ruler || lane >= clips.Length)
        {
            return null;
        }
        var scale = Timeline.ActualWidth / duration;
        var clip = clips[lane];
        return at.X >= clip.Start * scale && at.X <= Math.Max(clip.End * scale, clip.Start * scale + 2) ? clip : null;
    }

    private void TimelinePressed(object sender, PointerRoutedEventArgs e)
    {
        var point = e.GetCurrentPoint(Timeline);
        if (duration <= 0 || Timeline.ActualWidth <= 0 || !point.Properties.IsLeftButtonPressed)
        {
            return;
        }
        var clip = ClipAt(point.Position);
        Select(clip?.Id);
        if (clip is null)
        {
            Timeline.CapturePointer(e.Pointer);
            engine.Seek(TimeAt(point.Position.X));
            return;
        }
        if (!clip.Trims)
        {
            return;
        }
        var scale = Timeline.ActualWidth / duration;
        // On a narrow clip each handle takes at most a third, so that both stay in reach.
        var grip = Math.Min(Grip, (clip.End - clip.Start) * scale / 3);
        var left = point.Position.X - clip.Start * scale <= grip;
        if ((left || clip.End * scale - point.Position.X <= grip) && Timeline.CapturePointer(e.Pointer))
        {
            var bar = Timeline.Children.OfType<Border>().First(b => ((Clip)b.Tag).Id == clip.Id);
            dragged = (clip, left, left ? clip.Start : clip.End, bar);
        }
    }

    private void TimelineMoved(object sender, PointerRoutedEventArgs e)
    {
        var point = e.GetCurrentPoint(Timeline);
        if (duration <= 0 || !point.Properties.IsLeftButtonPressed || Timeline.ActualWidth <= 0)
        {
            return;
        }
        if (dragged is var (clip, left, _, bar))
        {
            // The engine holds the edge to the same limits when it is dropped.
            const double shortest = 0.04;
            var time = left
                ? Math.Max(clip.Low, Math.Min(TimeAt(point.Position.X), clip.End - shortest))
                : Math.Min(clip.High, Math.Max(TimeAt(point.Position.X), clip.Start + shortest));
            Place(bar, left ? time : clip.Start, left ? clip.End : time);
            dragged = (clip, left, time, bar);
        }
        else if (Timeline.PointerCaptures?.Count > 0)
        {
            // Scrubbing, which began on an empty part.
            engine.Seek(TimeAt(point.Position.X));
        }
    }

    private void TimelineReleased(object sender, PointerRoutedEventArgs e)
    {
        if (dragged is var (clip, left, time, _))
        {
            dragged = null;
            if (time != (left ? clip.Start : clip.End))
            {
                engine.TrimClip(clip.Id, left ? Trim.DragStart : Trim.DragEnd, time);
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
