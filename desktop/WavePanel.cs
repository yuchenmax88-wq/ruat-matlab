using System;
using System.Collections;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.Windows.Forms;

internal sealed class WavePanel : Control
{
    private double[] t = new double[0], y = new double[0];
    private string sampleName,sampleUnit;
    private object sampleCount;
    private bool chinese;
    private Color frame=Color.SlateGray,line=Color.SteelBlue;
    private const int PaddingPixels = 30;
    public WavePanel() { DoubleBuffered = true; BackColor = Color.White; Dock = DockStyle.Fill; }

    internal void SetPresentation(WorkbenchPalette colors,bool useChinese)
    {
        chinese=useChinese;BackColor=colors.Surface;ForeColor=colors.Text;
        frame=colors.Outline;line=colors.Plot;Invalidate();
    }
    internal string Heading
    {
        get
        {
            if(t.Length==0)return chinese?"暂无结果。请运行已保存的工程。":"No result. Run a saved project.";
            return String.Format(CultureInfo.InvariantCulture,chinese?"{0} [{1}]  ·  {3} 个采样点中显示 {2} 个":"{0} [{1}]  ·  {2} of {3} samples",
                sampleName,sampleUnit,t.Length,sampleCount);
        }
    }
    internal void Clear()
    {
        t = new double[0]; y = t; sampleName=sampleUnit=null;sampleCount=null;Invalidate();
    }
    internal void ShowChannel(IDictionary<string, object> preview, int index)
    {
        var channels = JsonView.List(preview["channels"]);
        var channel = JsonView.Map(channels[index]);
        var times = JsonView.List(preview["time_s"]);
        var vals = JsonView.List(channel["values"]);
        if (times.Count != vals.Count) throw new InvalidOperationException("Invalid waveform preview.");
        t = new double[times.Count]; y = new double[vals.Count];
        for (int i = 0; i < t.Length; ++i)
        {
            t[i] = Convert.ToDouble(times[i], CultureInfo.InvariantCulture);
            y[i] = Convert.ToDouble(vals[i], CultureInfo.InvariantCulture);
        }
        sampleName=(string)channel["name"];sampleUnit=(string)channel["unit"];sampleCount=preview["samples"];
        Invalidate();
    }
    private static double Fraction(double v, double min, double max)
    {
        if (min == max) return 0.5;
        double span = max - min;
        if (!Double.IsInfinity(span)) return (v - min) / span;
        return (v * 0.5 - min * 0.5) / (max * 0.5 - min * 0.5);
    }
    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);
        using(var ink=new SolidBrush(ForeColor))
        using(var dot=new SolidBrush(line))
        using(var axes=new Pen(frame))
        using(var trace=new Pen(line))
        {
            e.Graphics.DrawString(Heading, Font, ink, 8, 5);
            if (t.Length == 0 || Width < 90 || Height < 90) return;
            int p = PaddingPixels;
            var r = new Rectangle(p, p, Width - 2 * p, Height - 2 * p);
            e.Graphics.DrawRectangle(axes, r);
            double min = y[0], max = y[0];
            foreach (double v in y) { min = Math.Min(min, v); max = Math.Max(max, v); }
            PointF previous = new PointF();
            for (int i = 0; i < t.Length; ++i)
            {
                var point = new PointF((float)(r.Left + Fraction(t[i], t[0], t[t.Length - 1]) * r.Width),
                    (float)(r.Bottom - Fraction(y[i], min, max) * r.Height));
                if (i == 0) e.Graphics.FillEllipse(dot, point.X - 2, point.Y - 2, 4, 4);
                else e.Graphics.DrawLine(trace, previous, point);
                previous = point;
            }
            e.Graphics.DrawString(String.Format(CultureInfo.InvariantCulture, "{0:G5} … {1:G5} s  |  {2:G6} … {3:G6}",
                t[0], t[t.Length - 1], min, max), Font, ink, 8, r.Bottom + 3);
        }
    }
}

internal static class JsonView
{
    public static IDictionary<string,object> Map(object value) { return (IDictionary<string,object>)value; }
    public static IList List(object value) { return (IList)value; }
    public static IDictionary<string,object> Parse(string input)
    {
        var serializer=new System.Web.Script.Serialization.JavaScriptSerializer();
        serializer.MaxJsonLength=16*1024*1024;
        return Map(serializer.DeserializeObject(input));
    }
}
