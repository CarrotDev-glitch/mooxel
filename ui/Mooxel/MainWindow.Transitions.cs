using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;
using Windows.Foundation;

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

    /// <summary>The box drawn over a cut: the clip that carries the transition, and which of its ends.</summary>
    private readonly List<(Rect Box, string Clip, bool AtEnd)> chips = new();
    private (string Clip, bool AtEnd)? chosenTransition;

    private void SetTransition(Clip clip, bool atEnd, int number)
    {
        var length = double.IsNaN(TransitionLength.Value) ? 0.6 : TransitionLength.Value;
        engine.EditTimeline(clip.Id, atEnd ? TimelineOp.TransitionOut : TimelineOp.TransitionIn, number, length);
    }

    /// <summary>A click applies to the selected clip, at the end nearer the playhead.</summary>
    private void TransitionPicked(object sender, ItemClickEventArgs e) =>
        ApplyToSelected(Array.IndexOf(TransitionNames, (string)e.ClickedItem));

    private void ApplyToSelected(int number)
    {
        // A chosen box wins over the selected clip.
        if (chosenTransition is var (id, atEnd) && clips.FirstOrDefault(c => c.Id == id) is { } held)
        {
            SetTransition(held, atEnd, number);
            return;
        }
        var clip = clips.FirstOrDefault(c => c.Id == selected);
        if (clip is null)
        {
            Note.Text = "Select a clip next to a cut first.";
            return;
        }
        SetTransition(clip, engine.Status().Time > (clip.Start + clip.End) / 2, number);
    }

    private void RemoveTransitions(object sender, RoutedEventArgs e)
    {
        if (!RemoveChosenTransition())
        {
            Note.Text = "Click a transition on the timeline first.";
        }
    }

    private bool RemoveChosenTransition()
    {
        if (chosenTransition is not var (id, atEnd) || clips.FirstOrDefault(c => c.Id == id) is not { } clip)
        {
            return false;
        }
        chosenTransition = null;
        SetTransition(clip, atEnd, -1);
        return true;
    }

    private bool PressTransition(Point at)
    {
        var hit = chips.LastOrDefault(c => c.Box.Contains(at));
        chosenTransition = hit.Clip is null ? null : (hit.Clip, hit.AtEnd);
        if (hit.Clip is null)
        {
            return false;
        }
        Note.Text = "Transition chosen: Delete removes it, a name in the list replaces it.";
        DrawTimeline();
        return true;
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

    /// <summary>One box per transition, across the overlap of its two clips and over both their lanes.</summary>
    private void DrawTransitions()
    {
        chips.Clear();
        foreach (var clip in clips)
        {
            DrawTransition(clip, clip.TransitionIn, false);
            DrawTransition(clip, clip.TransitionOut, true);
        }
    }

    private void DrawTransition(Clip clip, string value, bool atEnd)
    {
        var parts = value.Split(':', 2);
        if (parts.Length < 2 || !double.TryParse(parts[0], CultureInfo.InvariantCulture, out var length))
        {
            return;
        }
        var (from, to) = atEnd ? (clip.End - length, clip.End) : (clip.Start, clip.Start + length);
        // The other clip of the cut overlaps this end, or meets it. A black fade has none.
        var other = parts[1].StartsWith("black") ? null : clips.FirstOrDefault(c => c.Id != clip.Id && c.Kind == clip.Kind
            && (atEnd ? c.Start > clip.Start && c.Start < clip.End + 0.06 && c.End > clip.End
                      : c.Start < clip.Start && c.End > clip.Start - 0.06 && c.End < clip.End));
        if (other is not null)
        {
            var (a, b) = atEnd ? (other.Start, clip.End) : (clip.Start, other.End);
            if (b - a > 0.02)
            {
                (from, to) = (a, b);
            }
        }
        var first = Math.Min(clip.Lane, other?.Lane ?? clip.Lane);
        var last = Math.Max(clip.Lane, other?.Lane ?? clip.Lane);
        var box = new Rect(X(from), Ruler + first * Lane + 8, Math.Max(10, (to - from) * Scale),
            (last - first + 1) * Lane - 16);
        var chip = new Border
        {
            Width = box.Width,
            Height = box.Height,
            Background = new SolidColorBrush(Windows.UI.Color.FromArgb(190, 0xE0, 0x8A, 0x20)),
            BorderBrush = new SolidColorBrush(Microsoft.UI.Colors.White),
            BorderThickness = new Thickness(chosenTransition == (clip.Id, atEnd) ? 2 : 0),
            CornerRadius = new CornerRadius(3),
            IsHitTestVisible = false,
            Child = new TextBlock { Text = parts[1], FontSize = 10, TextTrimming = TextTrimming.CharacterEllipsis },
        };
        Canvas.SetLeft(chip, box.X);
        Canvas.SetTop(chip, box.Y);
        Timeline.Children.Add(chip);
        chips.Add((box, clip.Id, atEnd));
    }
}
