using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Text;
using System.Windows.Forms;

internal sealed class CategorySpec
{
    internal readonly string Delimiter,Name,Witness;
    internal readonly bool Header;
    internal readonly int Width,Column;
    internal CategorySpec(string delimiter,bool header,int column,MappedColumns layout)
    {
        if(layout==null||column<1||column>layout.Names.Length)
            throw new ArgumentException("Choose one inspected physical text column.");
        Delimiter=delimiter;Header=header;Column=column;Width=layout.Names.Length;
        Name=layout.Names[column-1];Witness=layout.Witness;
    }
    internal string[] Arguments(string file)
    {
        return new[]{"science-categories",file,Delimiter,Header?"header":"no-header",Column.ToString(CultureInfo.InvariantCulture),Witness};
    }
}

internal sealed class CategoryEntry
{
    internal readonly string Label;
    internal readonly int Count,FirstRow;
    internal CategoryEntry(string label,int count,int row){Label=label;Count=count;FirstRow=row;}
}

internal sealed class CategorySnapshot
{
    internal readonly CategorySpec Spec;
    internal readonly string Path;
    internal readonly int Rows,Missing,Counted,Maximum;
    internal readonly ReadOnlyCollection<CategoryEntry> Counts;
    private static readonly UTF8Encoding Strict=new UTF8Encoding(false,true);

    internal CategorySnapshot(string path,CategorySpec spec,IDictionary<string,object> raw)
    {
        if(!Object.Equals(raw["schema"],"ruat-categories/1")||!Object.Equals(raw["status"],"computed")||
            !Object.Equals(raw["sampled"],false)||!Object.Equals(raw["order"],"first_physical_row")||
            !Object.Equals(raw["blank"],"empty_or_ascii_blank")||!Object.Equals(raw["identity"],"exact_utf8")||
            !Object.Equals(raw["delimiter"],spec.Delimiter)||!Object.Equals(raw["header"],spec.Header)||
            !Object.Equals(raw["width"],spec.Width)||!Object.Equals(raw["witness"],spec.Witness)||
            !Object.Equals(raw["column"],spec.Column)||!Object.Equals(raw["name"],spec.Name))
            throw new InvalidDataException("Category response does not match the inspected column and exact label policy.");
        Path=path;Spec=spec;
        Rows=SciencePreview.Count(raw["rows"],0,100000);Missing=SciencePreview.Count(raw["missing"],0,Rows);
        Counted=SciencePreview.Count(raw["counted"],0,Rows);
        var list=JsonView.List(raw["categories"]);
        if(list.Count>32||list.Count>Counted)throw new InvalidDataException("Invalid category count shape.");
        var seen=new HashSet<string>(StringComparer.Ordinal);
        var items=new CategoryEntry[list.Count];
        int min=spec.Header?2:1,previous=min-1,sum=0,largest=0;
        for(int i=0;i<items.Length;i++)
        {
            var item=JsonView.Map(list[i]);var label=item["label"] as string;
            if(label==null||label.Trim(' ','\t').Length==0||Strict.GetByteCount(label)>96||!seen.Add(label))
                throw new InvalidDataException("Invalid or duplicate exact category label.");
            int first=SciencePreview.Count(item["first_row"],min,min+Rows-1),count=SciencePreview.Count(item["count"],1,Rows);
            if(first<=previous||count>min+Rows-first)
                throw new InvalidDataException("Category first rows are not in source order or counts exceed the available rows.");
            items[i]=new CategoryEntry(label,count,first);previous=first;
            sum+=count;largest=Math.Max(largest,count);
        }
        if(sum!=Counted||sum+Missing!=Rows)
            throw new InvalidDataException("Category counts do not account for every source record.");
        Counts=Array.AsReadOnly(items);Maximum=largest;
    }

    // Quote labels; expose invisible spacing/format and distinct combining
    // marks without changing the exact labels stored in the snapshot.
    internal static string ShowLabel(string value)
    {
        var text=new StringBuilder("\"");
        for(int i=0;i<value.Length;i++)
        {
            char c=value[i];var kind=CharUnicodeInfo.GetUnicodeCategory(value,i);
            bool pair=Char.IsHighSurrogate(c)&&i+1<value.Length&&Char.IsLowSurrogate(value[i+1]);
            if(c=='"'||c=='\\'){text.Append('\\').Append(c);continue;}
            if(c=='\t'){text.Append("\\t");continue;}
            bool escape=kind==UnicodeCategory.Control||kind==UnicodeCategory.Format||
                kind==UnicodeCategory.NonSpacingMark||kind==UnicodeCategory.SpacingCombiningMark||
                kind==UnicodeCategory.EnclosingMark||kind==UnicodeCategory.LineSeparator||
                kind==UnicodeCategory.ParagraphSeparator||kind==UnicodeCategory.SpaceSeparator&&
                (c!=' '||i==0||i==value.Length-1||value[i-1]==' '||value[i+1]==' ');
            if(escape)
            {
                if(pair)text.Append("\\U").Append(Char.ConvertToUtf32(c,value[++i]).ToString("X8",CultureInfo.InvariantCulture));
                else text.Append("\\u").Append(((int)c).ToString("X4",CultureInfo.InvariantCulture));
            }
            else
            {
                text.Append(c);
                if(pair)text.Append(value[++i]);
            }
        }
        return text.Append('"').ToString();
    }
}

internal sealed class CategoryFrame
{
    internal readonly CategorySnapshot View;
    internal readonly Rectangle Box;
    internal CategoryFrame(CategorySnapshot view,Rectangle box){View=view;Box=box;}
    private float Span {get{return Box.Width/(float)View.Counts.Count;}}
    internal float Mid(int i){return Box.Left+Span*(i+.5f);}
    internal RectangleF Bar(int i)
    {
        float width=.66f*Span,height=(float)(Box.Height*(double)View.Counts[i].Count/View.Maximum);
        return new RectangleF(Mid(i)-width/2,Box.Bottom-height,width,height);
    }
    internal int Hit(float x)
    {
        return x<Box.Left||x>Box.Right||View.Counts.Count==0?-1:
            Math.Min(View.Counts.Count-1,(int)((x-Box.Left)/Span));
    }
}

internal sealed class CategoryPlotPanel:Control
{
    private CategorySnapshot view;
    private CategoryFrame painted;
    private int selected=-1;
    private bool chinese;
    private Color ink=Color.FromArgb(29,95,159),outline=Color.SlateGray;
    internal event Action<int> Picked;
    internal CategorySnapshot View {get{return view;}}
    internal CategoryFrame Painted {get{return painted;}}
    internal Color BarInk {get{return ink;}}
    internal CategoryPlotPanel()
    {Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;BackColor=Color.White;ForeColor=Color.Black;}
    private string T(string en,string zh){return chinese?zh:en;}
    internal void Present(WorkbenchPalette palette,bool zh)
    {
        chinese=zh;ink=palette.Plot;outline=palette.Outline;BackColor=palette.Surface;ForeColor=palette.Text;
        AccessibleName=T("Exact category count bars. Left, Right, Home and End select an indexed category.",
            "精确类别频数柱图。左右键、Home 和 End 选择编号类别。");
        Invalidate();
    }
    internal void Bind(CategorySnapshot next,int index)
    {
        if(view==next&&selected==index)return;
        if(view!=next)painted=null;
        view=next;selected=index;Invalidate();
    }
    protected override void OnSizeChanged(EventArgs e){base.OnSizeChanged(e);painted=null;Invalidate();}
    protected override void OnGotFocus(EventArgs e){base.OnGotFocus(e);Invalidate();}
    protected override void OnLostFocus(EventArgs e){base.OnLostFocus(e);Invalidate();}
    private void Pick(int i)
    {
        if(view==null||i<0||i>=view.Counts.Count||i==selected)return;
        selected=i;var handler=Picked;if(handler!=null)handler(i);Invalidate();
    }
    protected override void OnMouseDown(MouseEventArgs e)
    {
        if(e.Button==MouseButtons.Left&&painted!=null&&e.Y>=painted.Box.Top&&e.Y<=painted.Box.Bottom)
        {Focus();Pick(painted.Hit(e.X));}
        base.OnMouseDown(e);
    }
    protected override bool IsInputKey(Keys key)
    {
        switch(key&Keys.KeyCode)
        {
            case Keys.Left:case Keys.Right:case Keys.Home:case Keys.End:return true;
            default:return base.IsInputKey(key);
        }
    }
    protected override void OnKeyDown(KeyEventArgs e)
    {
        if(e.Modifiers==Keys.None&&view!=null&&view.Counts.Count>0)
        {
            switch(e.KeyCode)
            {
                case Keys.Left:Pick(Math.Max(0,selected-1));break;
                case Keys.Right:Pick(Math.Min(view.Counts.Count-1,selected+1));break;
                case Keys.Home:Pick(0);break;
                case Keys.End:Pick(view.Counts.Count-1);break;
                default:base.OnKeyDown(e);return;
            }
            e.Handled=true;e.SuppressKeyPress=true;
        }
        base.OnKeyDown(e);
    }
    private void Label(Graphics graphics,string text,Rectangle box,TextFormatFlags pos=TextFormatFlags.Left)
    {
        if(box.Width<2||box.Height<2)return;
        TextRenderer.DrawText(graphics,text,Font,box,ForeColor,TextFormatFlags.NoPrefix|TextFormatFlags.SingleLine|
            TextFormatFlags.EndEllipsis|TextFormatFlags.NoPadding|TextFormatFlags.VerticalCenter|pos);
    }
    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);painted=null;var g=e.Graphics;
        if(view==null||Width<210||Height<125)
        {
            Label(g,view==null?T("Choose one explicit text category column.","请选择一个文本分类列。"):
                T("Enlarge the result pane to draw the bars.","请扩大结果窗格以绘制柱图。"),
                ClientRectangle,TextFormatFlags.HorizontalCenter);return;
        }
        var rect=new Rectangle(72,34,Width-96,Height-84);
        var frame=new CategoryFrame(view,rect);painted=frame;
        Label(g,T("Count [records]","频数［记录条数］"),new Rectangle(7,4,Width-14,22));
        Label(g,T("Category # (see exact labels in list)","类别编号（精确标签见列表）"),
            new Rectangle(rect.Left,rect.Bottom+24,rect.Width,22),TextFormatFlags.HorizontalCenter);
        Label(g,"0",new Rectangle(4,rect.Bottom-9,rect.Left-10,18),TextFormatFlags.Right);
        if(view.Maximum>0)
            Label(g,view.Maximum.ToString(CultureInfo.InvariantCulture),new Rectangle(4,rect.Top-9,rect.Left-10,18),TextFormatFlags.Right);
        using(var pen=new Pen(outline))
        using(var fill=new SolidBrush(ink))
        {
            g.DrawRectangle(pen,rect);
            int step=Math.Max(1,(int)Math.Ceiling(28d*view.Counts.Count/rect.Width));
            for(int i=0;i<view.Counts.Count;i++)
            {
                var bar=frame.Bar(i);g.FillRectangle(fill,bar);
                if(bar.Width>=3&&bar.Height>=2)g.DrawRectangle(pen,bar.X,bar.Y,bar.Width,bar.Height);
                if(i%step==0||i==selected)
                    Label(g,(i+1).ToString(CultureInfo.InvariantCulture),new Rectangle((int)frame.Mid(i)-12,rect.Bottom+4,24,18),
                        TextFormatFlags.HorizontalCenter);
            }
        }
        if(view.Counts.Count==0)
            Label(g,view.Rows==0?T("Zero data rows","数据行数为零"):T("All labels are missing","所有类别字段均缺测"),
                rect,TextFormatFlags.HorizontalCenter);
        if(selected>=0&&selected<view.Counts.Count)
        {
            var bar=frame.Bar(selected);
            using(var pen=new Pen(ForeColor,1.3f){DashStyle=System.Drawing.Drawing2D.DashStyle.Dash})
                g.DrawRectangle(pen,bar.Left,rect.Top,bar.Width,rect.Height);
        }
        if(Focused)ControlPaint.DrawFocusRectangle(g,new Rectangle(1,1,Width-2,Height-2),ForeColor,BackColor);
    }
}
