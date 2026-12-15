using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.Windows.Forms;

internal enum CanvasScopeState { Ready, Paused, Running, Finished, Failed, Stopped }
internal enum CanvasScopeIntentKind
{
    Start, Continue, Pause, Step, Stop, Review, Live, PreviousPage, NextPage, SelectScope, ExportCsv
}

internal sealed class CanvasScopeIntent
{
    internal readonly CanvasScopeIntentKind Kind;
    internal readonly long RunToken, DisplaySequence;
    internal readonly int ScopeIndex, StartIndex;
    internal readonly bool SealedReview;
    internal CanvasScopeIntent(CanvasScopeIntentKind kind,CanvasScopeFrame frame,int scope,int start)
    {
        Kind=kind;RunToken=frame.RunToken;DisplaySequence=frame.DisplaySequence;
        SealedReview=frame.SealedReview;ScopeIndex=scope;StartIndex=start;
    }
}

// Values already decoded from the owned worker's verified bits. This view never
// reconstructs solver times or exposes these doubles as input to CSV export.
internal struct CanvasScopeSample
{
    internal readonly double Time,Value;
    internal CanvasScopeSample(double time,double value){Time=time;Value=value;}
}

internal sealed class CanvasScopeChannelInfo
{
    internal readonly string Name,Unit;
    internal CanvasScopeChannelInfo(string name,string unit)
    {
        // CanvasWaveReader validates the wire names and units. These local
        // bounds also keep an independently hosted view safe from giant labels.
        if(String.IsNullOrEmpty(name)||name.Length>48||String.IsNullOrEmpty(unit)||unit.Length>96)
            throw new ArgumentException("Invalid Scope name or unit.");
        Name=name;Unit=unit;
    }
    internal string Caption {get{return Name+" ["+Unit+"]";}}
}

internal sealed class CanvasScopeFrame
{
    internal const int RecentLimit=2048,PageLimit=512,ChannelLimit=12;
    internal readonly long RunToken,DisplaySequence;
    internal readonly CanvasScopeState State;
    internal readonly bool Busy,Sealed,SealedReview,CanReview,CanExportCsv;
    internal readonly int ScopeIndex,Committed,StartIndex;
    private readonly CanvasScopeChannelInfo[] channels;
    private readonly CanvasScopeSample[] samples;

    // Controller fences tab/revision/worker/epoch/page and owns all durable
    // data. A frame has one real contiguous ordinal slice of one Scope only.
    // Empty is explicit, including when the host is waiting for a new channel.
    internal CanvasScopeFrame(long runToken,long displaySequence,CanvasScopeState state,bool busy,
        bool sealedTrace,bool sealedReview,bool canReview,bool canExportCsv,int committed,int startIndex,
        int scopeIndex,IList<CanvasScopeChannelInfo> known,IList<CanvasScopeSample> shown)
    {
        if(runToken<=0||displaySequence<=0||(int)state<(int)CanvasScopeState.Ready||(int)state>(int)CanvasScopeState.Stopped||
            known==null||shown==null||known.Count>ChannelLimit||committed<0||startIndex<0||startIndex>committed||
            shown.Count>committed-startIndex||shown.Count>(sealedReview?PageLimit:RecentLimit)||
            (known.Count==0?scopeIndex!=-1:scopeIndex<0||scopeIndex>=known.Count)||
            (shown.Count>0&&scopeIndex<0)||(!sealedReview&&shown.Count!=committed-startIndex)||
            ((state==CanvasScopeState.Ready||state==CanvasScopeState.Stopped)&&committed!=0)||
            ((sealedTrace||canReview||canExportCsv)&&(state!=CanvasScopeState.Finished||committed==0))||
            ((sealedReview||canReview||canExportCsv)&&!sealedTrace))
            throw new ArgumentException("Invalid Scope display range or state.");
        channels=new CanvasScopeChannelInfo[known.Count];
        var names=new HashSet<string>(StringComparer.Ordinal);
        for(int i=0;i<channels.Length;i++)
        {
            CanvasScopeChannelInfo channel=known[i];
            if(channel==null||!names.Add(channel.Name))throw new ArgumentException("Invalid Scope identity.");
            channels[i]=channel;
        }
        samples=new CanvasScopeSample[shown.Count];
        for(int i=0;i<samples.Length;i++)
        {
            var s=shown[i];
            if(!IsFinite(s.Time)||s.Time<0||!IsFinite(s.Value)||(i>0&&s.Time<=samples[i-1].Time))
                throw new ArgumentException("Expected actual ordered, finite simulation samples.");
            samples[i]=s;
        }
        RunToken=runToken;DisplaySequence=displaySequence;State=state;Busy=busy;Sealed=sealedTrace;
        SealedReview=sealedReview;CanReview=canReview;CanExportCsv=canExportCsv;Committed=committed;
        StartIndex=startIndex;ScopeIndex=scopeIndex;
    }

    internal int SampleCount {get{return samples.Length;}}
    internal int ChannelCount {get{return channels.Length;}}
    internal int EndExclusive {get{return StartIndex+SampleCount;}}
    internal CanvasScopeSample Sample(int i){return samples[i];}
    internal CanvasScopeChannelInfo Channel(int i){return channels[i];}
    internal static bool IsFinite(double v){return !Double.IsNaN(v)&&!Double.IsInfinity(v);}
}

internal sealed class CanvasScopeView : UserControl
{
    private readonly Label head=new Label{Name="CanvasScopeCaption"};
    private readonly Label selectedLabel=new Label{Name="CanvasScopeLabel"};
    private readonly ComboBox scope=new ComboBox{Name="CanvasScopeChannel"};
    private readonly TextBox readout=new TextBox{Name="CanvasScopeReadout"};
    private readonly CanvasScopePlot plot=new CanvasScopePlot{Name="CanvasScopePlot"};
    private readonly FlowLayoutPanel tools=new FlowLayoutPanel();
    private readonly Dictionary<CanvasScopeIntentKind,Button> commands=new Dictionary<CanvasScopeIntentKind,Button>();
    private readonly HashSet<CanvasScopeIntentKind> emitted=new HashSet<CanvasScopeIntentKind>();
    private CanvasScopeFrame current;
    private long runToken;
    private bool chinese,suppressSelector;
    internal event Action<CanvasScopeIntent> Intent;
    internal CanvasScopeFrame Current {get{return current;}}
    internal CanvasScopePlot Plot {get{return plot;}}

    internal CanvasScopeView()
    {
        Name="CanvasScope";Dock=DockStyle.Fill;MinimumSize=new Size(170,155);
        var outer=new TableLayoutPanel{Dock=DockStyle.Fill,RowCount=5,ColumnCount=1,Padding=new Padding(4)};
        outer.RowStyles.Add(new RowStyle(SizeType.Absolute,25));
        outer.RowStyles.Add(new RowStyle(SizeType.Absolute,57));
        outer.RowStyles.Add(new RowStyle(SizeType.Absolute,29));
        outer.RowStyles.Add(new RowStyle(SizeType.Absolute,25));
        outer.RowStyles.Add(new RowStyle(SizeType.Percent,100));
        head.Dock=DockStyle.Fill;head.TextAlign=ContentAlignment.MiddleLeft;head.AutoEllipsis=true;
        outer.Controls.Add(head,0,0);
        tools.Dock=DockStyle.Fill;tools.AutoScroll=true;tools.WrapContents=true;
        foreach(CanvasScopeIntentKind kind in new[]{CanvasScopeIntentKind.Start,CanvasScopeIntentKind.Step,CanvasScopeIntentKind.Continue,
            CanvasScopeIntentKind.Pause,CanvasScopeIntentKind.Stop,CanvasScopeIntentKind.Review,CanvasScopeIntentKind.Live,
            CanvasScopeIntentKind.PreviousPage,CanvasScopeIntentKind.NextPage,CanvasScopeIntentKind.ExportCsv})
        {
            var button=new Button{Name="CanvasScope"+kind,AutoSize=true,Margin=new Padding(1)};
            CanvasScopeIntentKind captured=kind;
            button.Click+=(s,e)=>Emit(captured);
            commands.Add(kind,button);tools.Controls.Add(button);
        }
        outer.Controls.Add(tools,0,1);
        var selection=new TableLayoutPanel{Dock=DockStyle.Fill,ColumnCount=2,RowCount=1,Margin=Padding.Empty};
        selection.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,52));
        selection.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        selectedLabel.Dock=DockStyle.Fill;selectedLabel.TextAlign=ContentAlignment.MiddleLeft;
        selection.Controls.Add(selectedLabel,0,0);
        scope.Dock=DockStyle.Fill;scope.DropDownStyle=ComboBoxStyle.DropDownList;
        scope.SelectedIndexChanged+=OnScopeSelected;selection.Controls.Add(scope,1,0);
        outer.Controls.Add(selection,0,2);
        readout.Dock=DockStyle.Fill;readout.ReadOnly=true;
        outer.Controls.Add(readout,0,3);outer.Controls.Add(plot,0,4);
        Controls.Add(outer);
        Redraw();
    }

    internal void SetLanguage(bool useChinese){chinese=useChinese;Redraw();}

    // Host calls Reset for a new run or retirement, never for a page change.
    // It may reuse the UserControl, but no old frame can repopulate it.
    internal bool Reset(long nextRunToken)
    {
        if(nextRunToken<=runToken)return false;
        runToken=nextRunToken;current=null;emitted.Clear();Redraw();return true;
    }

    internal bool Present(CanvasScopeFrame frame)
    {
        if(frame==null||frame.RunToken!=runToken)return false;
        if(current!=null)
        {
            if(frame.DisplaySequence<=current.DisplaySequence||frame.Committed<current.Committed||
                (Terminal(current.State)&&(frame.State!=current.State||frame.Committed!=current.Committed))||
                (current.State!=CanvasScopeState.Ready&&frame.State==CanvasScopeState.Ready)||
                (current.Sealed&&!frame.Sealed)||!SameChannelIdentity(current,frame))
                return false;
        }
        current=frame;emitted.Clear();Redraw();return true;
    }

    private static bool Terminal(CanvasScopeState state)
    {
        return state==CanvasScopeState.Finished||state==CanvasScopeState.Failed||state==CanvasScopeState.Stopped;
    }

    private static bool SameChannelIdentity(CanvasScopeFrame old,CanvasScopeFrame next)
    {
        if(old.ChannelCount==0)return true; // no identities were reported yet
        if(old.ChannelCount!=next.ChannelCount)return false;
        for(int i=0;i<old.ChannelCount;i++)
        {
            if(old.Channel(i).Name!=next.Channel(i).Name||old.Channel(i).Unit!=next.Channel(i).Unit)return false;
        }
        return true;
    }

    private static string Number(int value){return value.ToString(CultureInfo.InvariantCulture);}
    private string LabelText(string en,string cn){return chinese?cn:en;}

    private string StateText(CanvasScopeState state)
    {
        switch(state)
        {
            case CanvasScopeState.Ready: return LabelText("Ready","待运行");
            case CanvasScopeState.Paused: return LabelText("Paused","已暂停");
            case CanvasScopeState.Running: return LabelText("Running","运行中");
            case CanvasScopeState.Finished: return LabelText("Finished","已完成");
            case CanvasScopeState.Failed: return LabelText("Failed","失败");
            default: return LabelText("Stopped","已停止");
        }
    }

    private string CommandText(CanvasScopeIntentKind kind)
    {
        switch(kind)
        {
            case CanvasScopeIntentKind.Start:return current==null||current.State==CanvasScopeState.Ready?
                LabelText("Start","开始"):LabelText("Start new run","开启新一次仿真");
            case CanvasScopeIntentKind.Step:return LabelText("Step","单步");
            case CanvasScopeIntentKind.Continue:return LabelText("Continue","继续");
            case CanvasScopeIntentKind.Pause:return LabelText("Pause","暂停");
            case CanvasScopeIntentKind.Stop:return LabelText("Stop","停止");
            case CanvasScopeIntentKind.Review:return LabelText("Review result","回看结果");
            case CanvasScopeIntentKind.Live:return LabelText("Recent window","实时近窗");
            case CanvasScopeIntentKind.PreviousPage:return LabelText("Previous page","上一页");
            case CanvasScopeIntentKind.NextPage:return LabelText("Next page","下一页");
            default:return LabelText("Export CSV...","导出 CSV…");
        }
    }

    private bool startAllowed=true;
    internal void SetStartAllowed(bool value)
    {
        if(startAllowed==value)return;
        startAllowed=value;Redraw();
    }

    private bool EnabledFor(CanvasScopeFrame frame,CanvasScopeIntentKind kind)
    {
        if(frame==null)return false;
        var state=frame.State;
        // The controller serializes actual actions. Pause / Stop are suitable
        // to latch while a boundary is in flight and never interrupt a commit.
        if(kind==CanvasScopeIntentKind.Pause)return state==CanvasScopeState.Running;
        if(kind==CanvasScopeIntentKind.Stop)return state==CanvasScopeState.Running||state==CanvasScopeState.Paused;
        if(frame.Busy)return false;
        switch(kind)
        {
            case CanvasScopeIntentKind.Start:return startAllowed&&(state==CanvasScopeState.Ready||state==CanvasScopeState.Stopped||state==CanvasScopeState.Failed||state==CanvasScopeState.Finished);
            case CanvasScopeIntentKind.Step:
            case CanvasScopeIntentKind.Continue:return state==CanvasScopeState.Paused;
            case CanvasScopeIntentKind.Review:return frame.Sealed&&frame.CanReview&&!frame.SealedReview;
            case CanvasScopeIntentKind.Live:return frame.SealedReview;
            case CanvasScopeIntentKind.PreviousPage:return frame.SealedReview&&frame.StartIndex>0;
            case CanvasScopeIntentKind.NextPage:return frame.SealedReview&&frame.SampleCount>0&&frame.EndExclusive<frame.Committed;
            case CanvasScopeIntentKind.ExportCsv:return frame.Sealed&&frame.CanExportCsv;
            case CanvasScopeIntentKind.SelectScope:return frame.ChannelCount>1;
            default:return false;
        }
    }

    private bool SelectorMatches()
    {
        int count=current==null?0:current.ChannelCount;
        if(scope.Items.Count!=count)return false;
        for(int i=0;i<count;i++)if((string)scope.Items[i]!=current.Channel(i).Caption)return false;
        return true;
    }

    private void RefreshSelector()
    {
        suppressSelector=true;
        try
        {
            if(!SelectorMatches())
            {
                scope.Items.Clear();
                if(current!=null)
                    for(int i=0;i<current.ChannelCount;i++)scope.Items.Add(current.Channel(i).Caption);
            }
            scope.SelectedIndex=current==null?-1:current.ScopeIndex;
            scope.Enabled=EnabledFor(current,CanvasScopeIntentKind.SelectScope);
        }
        finally{suppressSelector=false;}
    }

    private void Redraw()
    {
        foreach(var item in commands)
        {
            item.Value.Text=CommandText(item.Key);
            item.Value.Enabled=EnabledFor(current,item.Key);
        }
        selectedLabel.Text=LabelText("Scope:","通道：");
        scope.AccessibleName=LabelText("Scope channel and unit","Scope 通道与单位");
        readout.AccessibleName=LabelText("Last actual sample in the displayed range","显示范围内最后一个实际样本");
        RefreshSelector();
        plot.Present(current,chinese);
        if(current==null)
        {
            head.Text=LabelText("Scope: no active run","Scope：无当前运行");
            readout.Text=LabelText("No committed sample to display.","没有可显示的已提交样本。");
            return;
        }
        var frame=current;
        string mode=frame.SealedReview?LabelText("Sealed result page","已封存结果页"):LabelText("Recent window (not full history)","近窗（非完整历史）");
        string range=frame.SampleCount==0?LabelText("no samples shown","未显示样本"):
            Number(frame.StartIndex+1)+"–"+Number(frame.EndExclusive)+LabelText(" shown"," 已显示");
        head.Text=mode+" · "+StateText(frame.State)+" · "+range+" / "+Number(frame.Committed)+LabelText(" committed"," 已提交");
        if(frame.State==CanvasScopeState.Finished&&!frame.Sealed)
            head.Text+=frame.Busy?LabelText(" · Sealing result"," · 正在封存"):LabelText(" · Not sealed"," · 未封存");
        else if(frame.Busy)head.Text+=LabelText(" · Pending"," · 等待操作完成");
        if(frame.SampleCount==0)
        {
            readout.Text=LabelText("No committed sample to display.","没有可显示的已提交样本。");
            return;
        }
        var sample=frame.Sample(frame.SampleCount-1);
        readout.Text=LabelText("Last shown: ","最后显示：")+"t="+CanvasScopePlot.Exact(sample.Time)+" s  |  "+
            frame.Channel(frame.ScopeIndex).Name+" = "+CanvasScopePlot.Exact(sample.Value)+" "+frame.Channel(frame.ScopeIndex).Unit;
    }

    private void OnScopeSelected(object sender,EventArgs e)
    {
        if(suppressSelector||current==null)return;
        var frame=current;
        int requested=scope.SelectedIndex;
        RefreshSelector(); // no result, identity or curve changes optimistically
        if(requested>=0&&requested<frame.ChannelCount&&requested!=frame.ScopeIndex&&
            EnabledFor(frame,CanvasScopeIntentKind.SelectScope))
            Publish(CanvasScopeIntentKind.SelectScope,frame,requested,frame.StartIndex);
    }

    private void Emit(CanvasScopeIntentKind kind)
    {
        var frame=current;
        if(!EnabledFor(frame,kind))return;
        int first=frame.StartIndex;
        if(kind==CanvasScopeIntentKind.Review)first=0;
        if(kind==CanvasScopeIntentKind.PreviousPage)first=Math.Max(0,first-CanvasScopeFrame.PageLimit);
        if(kind==CanvasScopeIntentKind.NextPage)first=frame.EndExclusive;
        Publish(kind,frame,frame.ScopeIndex,first);
    }

    private void Publish(CanvasScopeIntentKind kind,CanvasScopeFrame frame,int scopeIndex,int first)
    {
        var handler=Intent;
        // A button can be clicked again before an async acknowledgement.
        // Exactly one of each intent is emitted on this displayed frame;
        // only a newer accepted frame rearms it. Stop may still supersede Pause.
        if(handler!=null&&current==frame&&emitted.Add(kind))handler(new CanvasScopeIntent(kind,frame,scopeIndex,first));
    }
}


// Plot only real samples in the displayed ordinal slice; it intentionally
// uses simulation seconds and does not label the timestamps as civil time.
internal sealed class CanvasScopePlot : Control
{
    private CanvasScopeFrame current;
    private bool chinese;
    internal Rectangle PaintedArea {get;private set;}

    internal CanvasScopePlot()
    {
        Dock=DockStyle.Fill;DoubleBuffered=true;BackColor=SystemColors.Window;ForeColor=SystemColors.WindowText;
        SetStyle(ControlStyles.ResizeRedraw,true);
    }
    internal Color TraceInk {get{return SystemInformation.HighContrast?SystemColors.WindowText:Color.FromArgb(21,94,156);}}

    internal void Present(CanvasScopeFrame frame,bool useChinese)
    {
        current=frame;chinese=useChinese;PaintedArea=Rectangle.Empty;
        AccessibleName=useChinese?"真实仿真秒横轴的已提交波形":"Committed waveform on the actual simulation seconds axis";
        Invalidate();
    }

    internal static string Exact(double value)
    {
        if(value==0&&BitConverter.DoubleToInt64Bits(value)<0)return "-0";
        return value.ToString("G17",CultureInfo.InvariantCulture);
    }
    private static string AxisNumber(double value)
    {
        return value==0&&BitConverter.DoubleToInt64Bits(value)<0?"-0":value.ToString("G8",CultureInfo.InvariantCulture);
    }

    // Endpoints are exact, including adjacent binary64/subnormal values.
    // Halve only when subtraction overflows; halving all values could round a
    // genuine subnormal interval to zero and make the range disappear.
    internal static double Fraction(double value,double low,double high)
    {
        if(low==high)return 0.5;
        if(value<=low)return 0;
        if(value>=high)return 1;
        double span=high-low;
        return Double.IsInfinity(span)?(value*0.5-low*0.5)/(high*0.5-low*0.5):(value-low)/span;
    }

    internal static PointF Pixel(CanvasScopeSample sample,Rectangle area,double t0,double t1,double low,double high)
    {
        return new PointF((float)(area.Left+Fraction(sample.Time,t0,t1)*area.Width),
            (float)(area.Bottom-Fraction(sample.Value,low,high)*area.Height));
    }

    private void TextAt(Graphics g,string text,Rectangle target,TextFormatFlags align)
    {
        if(target.Width>0&&target.Height>0)
            TextRenderer.DrawText(g,text,Font,target,ForeColor,align|TextFormatFlags.NoPrefix|TextFormatFlags.EndEllipsis|
                TextFormatFlags.SingleLine|TextFormatFlags.VerticalCenter);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);
        PaintedArea=Rectangle.Empty;
        var frame=current;
        if(frame==null||frame.SampleCount==0)
        {
            TextAt(e.Graphics,chinese?"尚无已提交的样本":"No committed samples shown",
                ClientRectangle,TextFormatFlags.HorizontalCenter);
            return;
        }
        if(ClientSize.Width<130||ClientSize.Height<58)return;
        int axisLabel=Math.Min(124,Math.Max(52,ClientSize.Width/4)), bottom=ClientSize.Height-31;
        var area=Rectangle.FromLTRB(axisLabel,12,ClientSize.Width-14,bottom);
        if(area.Width<36||area.Height<14)return;
        PaintedArea=area;
        double t0=frame.Sample(0).Time,t1=frame.Sample(frame.SampleCount-1).Time;
        double low=frame.Sample(0).Value,high=low;
        for(int i=1;i<frame.SampleCount;i++)
        {
            double v=frame.Sample(i).Value;
            if(v<low)low=v;
            if(v>high)high=v;
        }
        using(var axes=new Pen(SystemColors.ControlDark))
        using(var pen=new Pen(TraceInk,1.6f))
        using(var marks=new SolidBrush(TraceInk))
        {
            e.Graphics.DrawRectangle(axes,area);
            var points=new PointF[frame.SampleCount];
            for(int i=0;i<points.Length;i++)points[i]=Pixel(frame.Sample(i),area,t0,t1,low,high);
            if(points.Length>1)e.Graphics.DrawLines(pen,points);
            for(int i=0;i<points.Length;i++)
            {
                PointF dot=points[i];
                float r=i==points.Length-1?3:1.5f;
                e.Graphics.FillEllipse(marks,dot.X-r,dot.Y-r,r*2,r*2);
            }
        }
        if(low==high)
            TextAt(e.Graphics,AxisNumber(low),new Rectangle(0,area.Top+area.Height/2-7,axisLabel-4,15),TextFormatFlags.Right);
        else
        {
            TextAt(e.Graphics,AxisNumber(high),new Rectangle(0,area.Top-7,axisLabel-4,15),TextFormatFlags.Right);
            TextAt(e.Graphics,AxisNumber(low),new Rectangle(0,area.Bottom-7,axisLabel-4,15),TextFormatFlags.Right);
        }
        if(t0==t1)
            TextAt(e.Graphics,AxisNumber(t0),new Rectangle(area.Left,area.Bottom+1,area.Width,15),TextFormatFlags.HorizontalCenter);
        else
        {
            int half=area.Width/2;
            TextAt(e.Graphics,AxisNumber(t0),new Rectangle(area.Left,area.Bottom+1,half,15),TextFormatFlags.Left);
            TextAt(e.Graphics,AxisNumber(t1),new Rectangle(area.Right-half,area.Bottom+1,half,15),TextFormatFlags.Right);
        }
        TextAt(e.Graphics,chinese?"仿真时间 (s)":"Simulation time (s)",
            new Rectangle(area.Left,area.Bottom+15,area.Width,15),TextFormatFlags.HorizontalCenter);
    }
}

