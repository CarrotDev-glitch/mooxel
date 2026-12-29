using System;
using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.ApplicationModel.DataTransfer;

namespace Mooxel;

public sealed partial class MainWindow
{
    /// <summary>In the order of `mx_render::transition::IDS`: the engine is given the place in this list.</summary>
    private static readonly string[] TransitionNames =
    {
        "fade", "dip", "dipw", "blackin", "blackout", "film", "flash", "defocus", "dream", "desat",
        "sepia", "ghost", "slide-l", "slide-r", "slide-u", "push", "spush", "whip", "glide", "slam",
        "drift", "tilt", "zoom-in", "zoom-out", "punch", "crash", "zblur", "pop", "spiral", "rubber",
        "tunnel", "focus", "wipe", "swipe", "barnh", "barnv", "curtain", "blinds", "slats", "corner",
        "zigzag", "cross", "iris", "irisc", "diamond", "star", "hex", "tri", "lens", "rsq",
        "burst", "bowtie", "clock", "fan", "pin", "rsoft", "rcorner", "dclock", "flipx", "flipy",
        "cube", "door", "page", "fold", "swing", "tumble", "carousel", "fall", "spin", "whirl",
        "twist", "roll", "pend", "vortex", "blur", "glitch", "rgb", "vhs", "static", "shake",
        "quake", "strobe", "flicker", "stutter", "jelly", "wave", "burn", "leak", "invert", "hue",
        "overexp", "noir", "neon", "cyan", "bloom", "poster", "haze", "after", "bounce", "unfold",
        "squeeze", "squash",
    };

    private string? dragged;

    private void TransitionsClicked(object sender, RoutedEventArgs e)
    {
        TransitionList.ItemsSource ??= TransitionNames;
        TransitionPanel.Visibility = TransitionsButton.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
    }

    private void SetTransition(Clip clip, bool atEnd, int number)
    {
        var length = double.IsNaN(TransitionLength.Value) ? 0.6 : TransitionLength.Value;
        length = Math.Min(length, Math.Max(0.1, clip.End - clip.Start));
        engine.EditTimeline(clip.Id, atEnd ? TimelineOp.TransitionOut : TimelineOp.TransitionIn, number, length);
    }

    /// <summary>A click applies to the selected clip, at the end nearer the playhead.</summary>
    private void TransitionPicked(object sender, ItemClickEventArgs e) =>
        ApplyToSelected(Array.IndexOf(TransitionNames, (string)e.ClickedItem));

    private void ApplyToSelected(int number)
    {
        var clip = clips.FirstOrDefault(c => c.Id == selected);
        if (clip is null)
        {
            Note.Text = "Select a clip first.";
            return;
        }
        SetTransition(clip, engine.Status().Time > (clip.Start + clip.End) / 2, number);
    }

    private void RemoveTransitions(object sender, RoutedEventArgs e)
    {
        var clip = clips.FirstOrDefault(c => c.Id == selected);
        if (clip is null)
        {
            Note.Text = "Select a clip first.";
            return;
        }
        if (clip.TrIn > 0)
        {
            SetTransition(clip, false, -1);
        }
        if (clip.TrOut > 0)
        {
            SetTransition(clip, true, -1);
        }
    }

    private void TransitionDragStarting(object sender, DragItemsStartingEventArgs e)
    {
        dragged = e.Items.FirstOrDefault() as string;
        if (dragged is not null)
        {
            e.Data.SetText(dragged);
            e.Data.RequestedOperation = DataPackageOperation.Copy;
        }
    }

    private void TimelineDragOver(object sender, DragEventArgs e)
    {
        var onClip = dragged is not null && ClipAt(e.GetPosition(Timeline)) is not null;
        e.AcceptedOperation = onClip ? DataPackageOperation.Copy : DataPackageOperation.None;
    }

    /// <summary>Dropped in the first half of a clip it goes on the start, else on the end.</summary>
    private void TimelineDrop(object sender, DragEventArgs e)
    {
        var at = e.GetPosition(Timeline);
        var clip = ClipAt(at);
        if (dragged is not null && clip is not null)
        {
            SetTransition(clip, TimeAt(at.X) > (clip.Start + clip.End) / 2, Array.IndexOf(TransitionNames, dragged));
        }
        dragged = null;
    }

    private void DrawTransition(Clip clip, double from, double length, double top)
    {
        if (length <= 0)
        {
            return;
        }
        var mark = new Rectangle
        {
            Width = Math.Max(2, Math.Min(length, clip.End - clip.Start) * Scale),
            Height = 6,
            Fill = new SolidColorBrush(Microsoft.UI.Colors.Orange),
            IsHitTestVisible = false,
        };
        Canvas.SetLeft(mark, X(from));
        Canvas.SetTop(mark, top);
        Timeline.Children.Add(mark);
    }
}
