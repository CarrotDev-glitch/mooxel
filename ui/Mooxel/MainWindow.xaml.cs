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

        var ready = status.Duration > 0 && status.Busy == 0;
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

    private void PlayClicked(object sender, RoutedEventArgs e) => engine.PlayPause();

    private void PositionChanged(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (!following)
        {
            engine.Seek(e.NewValue);
        }
    }

    private async void OpenClicked(object sender, RoutedEventArgs e)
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
