using System;
using System.Drawing;
using System.Windows.Forms;

internal sealed class ModelLibraryForm : Form
{
    private readonly ModelLibrary library;
    private readonly TextBox search=new TextBox();
    private readonly ListBox matches=new ListBox();
    private readonly TextBox detail=new TextBox();
    private readonly Button copy=new Button(), close=new Button();
    private readonly Label count=new Label();

    internal BuiltInModel SelectedModel { get; private set; }

    internal ModelLibraryForm(ModelLibrary library)
    {
        this.library=library;
        Text="Model Library / 模型库";
        AutoScaleDimensions=new SizeF(96F,96F);
        AutoScaleMode=AutoScaleMode.Dpi;
        ClientSize=new Size(870,550);
        MinimumSize=new Size(620,400);
        StartPosition=FormStartPosition.CenterParent;
        ShowInTaskbar=false;

        var whole=new TableLayoutPanel { Dock=DockStyle.Fill, ColumnCount=1, RowCount=4, Padding=new Padding(10) };
        whole.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        whole.RowStyles.Add(new RowStyle(SizeType.AutoSize));
        whole.RowStyles.Add(new RowStyle(SizeType.Percent,100));
        whole.RowStyles.Add(new RowStyle(SizeType.AutoSize));

        var prompt=new Label {Text="&Search / 搜索",AutoSize=true,Anchor=AnchorStyles.Left,Margin=new Padding(2,4,2,2)};
        prompt.TabIndex=0;
        search.Dock=DockStyle.Fill; search.TabIndex=1;search.MaxLength=180;
        search.AccessibleName="Search models / 搜索模型";
        search.AccessibleDescription="Filter by English or Chinese title, category or tag.";
        matches.Dock=DockStyle.Fill;matches.IntegralHeight=false;matches.TabIndex=0;
        matches.AccessibleName="Matching built-in models / 匹配的内置模型";
        detail.Dock=DockStyle.Fill;detail.ReadOnly=true;detail.Multiline=true;detail.ScrollBars=ScrollBars.Vertical;detail.TabIndex=1;
        detail.AccessibleName="Model scope and evidence / 模型及证据范围";
        var center=new TableLayoutPanel {Dock=DockStyle.Fill,ColumnCount=2,RowCount=1,TabIndex=2,Margin=new Padding(0,5,0,5)};
        center.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,44F));
        center.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,56F));
        center.Controls.Add(matches,0,0); center.Controls.Add(detail,1,0);

        var foot=new TableLayoutPanel {Dock=DockStyle.Fill,AutoSize=true,ColumnCount=3,RowCount=1,TabIndex=3};
        foot.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        foot.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        foot.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        count.TextAlign=ContentAlignment.MiddleLeft;count.Dock=DockStyle.Fill;count.AutoEllipsis=true;
        copy.Text="Save && Open Copy…";copy.AutoSize=true;copy.MinimumSize=new Size(156,30);copy.AccessibleName="Save and open a new model copy";
        close.Text="Close";close.AutoSize=true;close.MinimumSize=new Size(75,30);close.DialogResult=DialogResult.Cancel;
        foot.Controls.Add(count,0,0);foot.Controls.Add(copy,1,0);foot.Controls.Add(close,2,0);
        whole.Controls.Add(prompt,0,0);whole.Controls.Add(search,0,1);
        whole.Controls.Add(center,0,2);whole.Controls.Add(foot,0,3);
        Controls.Add(whole);
        CancelButton=close; // Enter while typing never starts a save.
        search.TextChanged+=(o,e)=>Refilter();
        matches.SelectedIndexChanged+=(o,e)=>DescribeSelection();
        matches.MouseDoubleClick+=(o,e)=>{if(matches.IndexFromPoint(e.Location)>=0)ChooseCopy();};
        copy.Click+=(o,e)=>ChooseCopy();
        Shown+=(o,e)=>search.Focus();
        Refilter();
    }

    private void Refilter()
    {
        var old=matches.SelectedItem as BuiltInModel;
        var rows=library.Search(search.Text);
        matches.BeginUpdate();
        try
        {
            matches.Items.Clear();
            foreach(var entry in rows)matches.Items.Add(entry);
            int index=Array.IndexOf(rows,old);
            matches.SelectedIndex=rows.Length==0?-1:Math.Max(0,index);
        }
        finally { matches.EndUpdate(); }
        count.Text=rows.Length+" / "+library.Count+" models";
        DescribeSelection();
    }

    private void DescribeSelection()
    {
        var model=matches.SelectedItem as BuiltInModel;
        copy.Enabled=model!=null;
        detail.Text=model==null?"No matching model. Try another term.":model.DetailText();
        detail.SelectionStart=0;detail.SelectionLength=0;detail.ScrollToCaret();
    }

    private void ChooseCopy()
    {
        var model=matches.SelectedItem as BuiltInModel;
        if(model==null)return;
        SelectedModel=model;
        DialogResult=DialogResult.OK;
        Close();
    }

    protected override bool ProcessCmdKey(ref Message msg,Keys keys)
    {
        if(LibraryKey(keys))return true;
        return base.ProcessCmdKey(ref msg,keys);
    }

    private bool LibraryKey(Keys key)
    {
        if(key==(Keys.Control|Keys.F)){search.Focus();search.SelectAll();return true;}
        if((key==Keys.Enter||key==Keys.Down)&&search.ContainsFocus)
        {
            if(matches.Items.Count>0) matches.Focus();
            return true;
        }
        if(key==Keys.Enter&&matches.ContainsFocus&&copy.Enabled){ChooseCopy();return true;}
        return false;
    }

    internal void SmokeChoose(string query,string expected, float scale)
    {
        // Exercise the same window, keyboard dispatch, controls and selection
        // as the visible UI without sending system keystrokes to another app.
        if(scale!=1F)Scale(new SizeF(scale,scale));
        PerformLayout();
        foreach(Control control in new Control[]{search,matches,detail,copy,close})
        {
            var box=RectangleToClient(control.RectangleToScreen(control.ClientRectangle));
            if(box.Width<50||box.Height<15||!ClientRectangle.Contains(box))
                throw new InvalidOperationException("Library layout clips a control at scale "+scale+".");
        }
        search.Text="DOES_NOT_MATCH_A_MODEL";
        if(copy.Enabled||matches.Items.Count!=0) throw new InvalidOperationException("Empty search retained a copy action.");
        search.Text=query;
        var selected=matches.SelectedItem as BuiltInModel;
        if(selected==null||selected.Id!=expected||SelectedModel!=null)
            throw new InvalidOperationException("Search did not identify exactly the requested model.");
        if(!detail.Text.Contains(selected.SourcePath)||!detail.Text.Contains("Evidence"))
            throw new InvalidOperationException("Evidence or provenance was not rendered.");
        if(!LibraryKey(Keys.Control|Keys.F)||!search.ContainsFocus) throw new InvalidOperationException("Ctrl+F did not focus search.");
        if(!LibraryKey(Keys.Enter)||!matches.ContainsFocus||SelectedModel!=null)
            throw new InvalidOperationException("Enter in search unexpectedly opened a copy.");
        if(!LibraryKey(Keys.Enter)||DialogResult!=DialogResult.OK||SelectedModel.Id!=expected)
            throw new InvalidOperationException("Keyboard selection did not choose a copy explicitly.");
    }
}
