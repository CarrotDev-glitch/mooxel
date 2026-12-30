using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;

namespace Mooxel;

/// <summary>A guide over the picture: 12 by 6 divisions, the HTML editor's defaults. It is not part of the video.</summary>
public sealed partial class MainWindow
{
    private void GridClicked(object sender, RoutedEventArgs e)
    {
        GridLines.Visibility = GridButton.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
        DrawGrid();
    }

    private void PreviewResized(object sender, SizeChangedEventArgs e) => DrawGrid();

    private void DrawGrid()
    {
        var (width, height) = (Preview.ActualWidth, Preview.ActualHeight);
        GridLines.Children.Clear();
        GridLines.Width = width;
        GridLines.Height = height;
        var brush = new SolidColorBrush(Windows.UI.Color.FromArgb(128, 0x5B, 0x8C, 0xFF));
        void Add(double x1, double y1, double x2, double y2) => GridLines.Children.Add(
            new Line { X1 = x1, Y1 = y1, X2 = x2, Y2 = y2, Stroke = brush, StrokeThickness = 1 });
        for (var i = 1; i < 12; i++)
        {
            Add(width * i / 12, 0, width * i / 12, height);
        }
        for (var i = 1; i < 6; i++)
        {
            Add(0, height * i / 6, width, height * i / 6);
        }
    }
}
