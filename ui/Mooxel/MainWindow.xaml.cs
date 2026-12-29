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
        double[] Keys, bool Hidden, bool Locked, string Kind, double Volume, double TrIn, double TrOut, string Name)
    {
        public static Clip Parse(string line)
        {
            var p = line.Split('\t');
            double Number(int i) => double.Parse(p[i], CultureInfo.InvariantCulture);
            var keys = p[7].Split(',', StringSplitOptions.RemoveEmptyEntries)
                .Select(k => double.Parse(k, CultureInfo.InvariantCulture)).ToArray();
            return new Clip(p[0], int.Parse(p[1], CultureInfo.InvariantCulture), Number(2), Number(3), Number(4),
                Number(5), p[6] == "1", keys, p[8] == "1", p[9] == "1", p[10], Number(11), Number(12), Number(13), p[14]);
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
        Shortcut(VirtualKey.S, () => engine.EditClip(Picked(), ClipOp.Split));
        Shortcut(VirtualKey.Delete, () => EditSelected(ClipOp.Delete));
        Shortcut(VirtualKey.Delete, () => EditSelected(ClipOp.RippleDelete), VirtualKeyModifiers.Shift);
        Shortcut(VirtualKey.D, () => EditSelected(ClipOp.Duplicate), VirtualKeyModifiers.Control);
        Shortcut(VirtualKey.Q, () => TrimSelected(Trim.RippleStart));
        Shortcut(VirtualKey.W, () => TrimSelected(Trim.RippleEnd));
        Shortcut(VirtualKey.Z, engine.Undo, VirtualKeyModifiers.Control);
        Shortcut(VirtualKey.Y, engine.Redo, VirtualKeyModifiers.Control);
        Shortcut(VirtualKey.Z, engine.Redo, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift);
        Shortcut(VirtualKey.Escape, () => Select(null));
        TimelineShortcuts();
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
        // The buttons never take the focus, and without it somewhere in the window no shortcut is heard.
        Root.IsTabStop = true;
        Root.UseSystemFocusVisuals = false;
        Root.Loaded += (_, _) => TakeKeys();
        Root.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) => TakeKeys()), true);
        Activated += (_, _) => TakeKeys();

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
        if (status.Revision != revision && gesture is null)
        {
            revision = status.Revision;
            duration = status.Duration;
            clips = engine.Clips().Split('\n', StringSplitOptions.RemoveEmptyEntries).Select(Clip.Parse).ToArray();
            if (beforeCopy is not null && clips.FirstOrDefault(c => !beforeCopy.Contains(c.Id)) is { } copy)
            {
                selected = copy.Id;
                picked.Clear();
                beforeCopy = null;
            }
            // A deleted clip cannot stay selected.
            if (!clips.Any(c => c.Id == selected))
            {
                selected = null;
            }
            picked.IntersectWith(clips.Select(c => c.Id));
            if (selected is not null)
            {
                picked.Add(selected);
            }
            chosenKey = null;
            ReadMarks();
            DrawTimeline();
        }
        if (duration > 0)
        {
            ShowRate(status.Rate);
            Follow(status.Time, status.Playing == 1);
            Canvas.SetLeft(playhead, X(status.Time));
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

    private void TakeKeys() => Root.Focus(FocusState.Programmatic);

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
        if (how == ClipOp.Delete && chosenKey is var (id, time))
        {
            chosenKey = null;
            engine.EditTimeline(id, TimelineOp.DeleteKeys, time);
            return;
        }
        beforeCopy = how == ClipOp.Duplicate ? clips.Select(c => c.Id).ToHashSet() : null;
        engine.EditClip(Picked(), how);
    }

    private void Select(string? id)
    {
        selected = id;
        picked.Clear();
        chosenKey = null;
        if (id is not null)
        {
            picked.Add(id);
        }
        DrawTimeline();
    }

    private void DrawTimeline()
    {
        Timeline.Children.Clear();
        DrawHeaders();
        Timeline.Height = Ruler + (clips.Length == 0 ? 0 : clips.Max(c => c.Lane) + 1) * Lane;
        Timeline.Clip = new RectangleGeometry
        {
            Rect = new Windows.Foundation.Rect(0, 0, Timeline.ActualWidth, Timeline.Height),
        };
        if (duration <= 0 || Timeline.ActualWidth <= 0)
        {
            return;
        }
        SetScroll();
        DrawRuler();
        // The lowest layer first, so that what is above is drawn over it.
        foreach (var clip in clips.Reverse())
        {
            var chosen = picked.Contains(clip.Id);
            var wide = (clip.End - clip.Start) * Scale > 90;
            var bar = new Border
            {
                Height = Lane - 4,
                CornerRadius = new CornerRadius(4),
                Background = new SolidColorBrush(chosen ? Microsoft.UI.Colors.RoyalBlue : Microsoft.UI.Colors.SteelBlue),
                // The frame marks selected clips; its thick sides are the handles.
                BorderBrush = new SolidColorBrush(Microsoft.UI.Colors.DeepSkyBlue),
                BorderThickness = chosen ? new Thickness(4, 2, 4, 2) : new Thickness(0),
                Opacity = clip.Hidden ? 0.4 : 1,
                Child = new TextBlock
                {
                    // A narrow clip keeps its name and gives up its length.
                    Text = wide ? $"{clip.Name}  {clip.End - clip.Start:0.00} s" : clip.Name,
                    FontSize = 12,
                    Margin = new Thickness(6, 1, 6, 0),
                },
                Tag = clip,
            };
            Place(bar, clip.Start, clip.End);
            var top = Ruler + clip.Lane * Lane + 2;
            Canvas.SetTop(bar, top);
            Timeline.Children.Add(bar);
            if (clip.Kind == "a")
            {
                Stroke(X(clip.Start), X(clip.End), VolumeY(clip, clip.Volume), 1, Microsoft.UI.Colors.Gold);
            }
            DrawTransition(clip, clip.Start, clip.TrIn, top);
            DrawTransition(clip, clip.End - clip.TrOut, clip.TrOut, top);
            foreach (var key in clip.Keys.Distinct().Where(k => k >= clip.Start - 0.001 && k <= clip.End + 0.001))
            {
                var on = chosenKey == (clip.Id, key);
                Diamond(X(key), top + Lane - 9, on ? Microsoft.UI.Colors.Gold : Microsoft.UI.Colors.White);
            }
        }
        playhead.Height = Timeline.Height;
        Timeline.Children.Add(playhead);
        Canvas.SetLeft(playhead, X(engine.Status().Time));
    }

    private void Place(Border bar, double start, double end)
    {
        Canvas.SetLeft(bar, X(start));
        bar.Width = Math.Max(2, (Math.Min(end, duration) - start) * Scale);
    }

    private void TimelineSizeChanged(object sender, SizeChangedEventArgs e) => DrawTimeline();

    private double TimeAt(double x) => Math.Clamp(scroll + x / Scale, 0, duration);

    private Clip? ClipAt(Windows.Foundation.Point at)
    {
        var lane = (int)Math.Floor((at.Y - Ruler) / Lane);
        bool Under(Clip c) => c.Lane == lane && at.X >= X(c.Start) && at.X <= Math.Max(X(c.End), X(c.Start) + 2);
        if (at.Y < Ruler)
        {
            return null;
        }
        // Where two overlap, the selected one, so that it can still be taken hold of.
        return clips.FirstOrDefault(c => c.Id == selected && Under(c)) ?? clips.FirstOrDefault(Under);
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
            TakeKeys();
        }
    }

    private void LoopClicked(object sender, RoutedEventArgs e) => engine.SetLoop(LoopButton.IsChecked == true);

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
            TakeKeys();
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
        TakeKeys();
    }
}
