using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private sealed class BoundInput
    {
        internal string Alias,Input,Record,Value,Unit,Source,SourceState,Conditions,Review,Severity,ReviewEvidence,Reviewer,Evidence;
        internal static BoundInput Read(object value)
        {
            var d=JsonView.Map(value);
            if(!Object.Equals(d["identity_verified"],false))throw new InvalidDataException("Unexpected identity claim in input result.");
            return new BoundInput{
                Alias=(string)d["alias"],Input=(string)d["input"],Record=(string)d["record"],Value=(string)d["value"],
                Unit=(string)d["unit"],Source=(string)d["source"],SourceState=(string)d["source_state"],
                Conditions=(string)d["conditions"],Review=(string)d["review"],Severity=(string)d["severity"],
                ReviewEvidence=(string)d["review_evidence"],Reviewer=(string)d["reviewer"],Evidence=(string)d["evidence"]
            };
        }

        internal string Detail()
        {
            string revision=Record??"not stored (legacy Catalog)";
            string from=SourceState=="omitted_limit"?"not displayed: stored text exceeds the 1024-byte inspector limit":Source??"not stored";
            return "Model alias: "+Alias+"\r\nBinding: "+Input+"\r\nRecord: "+revision+
                "\r\nStored value: "+Value+" "+Unit+"\r\nSource text: "+from+
                "\r\nConditions: "+(Conditions??"not stored")+
                "\r\nDeclared review: "+(Review??"not stored")+" ("+Severity+")"+
                "\r\nReview evidence: "+(ReviewEvidence??"not recorded")+
                (Reviewer==null?"":"\r\nReviewer text: "+Reviewer)+
                (Evidence==null?"":"\r\nEvidence text: "+Evidence)+
                "\r\n\r\nLocal metadata only; identity, source and evidence were not independently verified.";
        }
    }

    private sealed class BindingPage
    {
        internal string Origin;
        internal int Offset,Total,Limit;
        internal long Revision;
        internal readonly List<BoundInput> Items=new List<BoundInput>();

        internal static BindingPage Read(DriverResult response,long revision,int offset)
        {
            if(response.Text.Length>256*1024)throw new InvalidDataException("Input page exceeds its response budget.");
            var d=JsonView.Parse(response.Text);
            if(response.Code!=0)
            {
                object message;
                throw new InvalidDataException(d.TryGetValue("message",out message)?(string)message:"Input page was rejected.");
            }
            if(!Object.Equals(d["schema"],1)||!Object.Equals(d["operation"],"binding-inspector")||!Object.Equals(d["status"],"ok"))
                throw new InvalidDataException("Use the matching engine build for database inspection.");
            var page=new BindingPage {Origin=(string)d["origin"],Offset=(int)d["offset"],Limit=(int)d["limit"],Total=(int)d["total"],Revision=revision};
            if(page.Origin!="locked"&&page.Origin!="legacy-catalog"&&page.Origin!="none")
                throw new InvalidDataException("Unknown source schema for binding inspection.");
            var rows=JsonView.List(d["items"]);
            if(page.Offset!=offset||page.Offset<0||page.Total<page.Offset||page.Total>4096||
                page.Limit!=32||rows.Count!=Math.Min(page.Limit,page.Total-page.Offset)||
                (page.Origin=="none"&&page.Total!=0))
                throw new InvalidDataException("Invalid bounded input page.");
            foreach(object item in rows)page.Items.Add(BoundInput.Read(item));
            return page;
        }
    }

    private TabPage databasePane;
    private readonly Button inspectBindings=new Button(),previousBindings=new Button(),nextBindings=new Button();
    private readonly TextBox bindingDetail=new TextBox();
    private readonly Label bindingInfo=new Label();
    private readonly ListView bindingList=new ListView();
    private bool bindingRender;

    private void InstallDatabasePanel(TabControl tabs)
    {
        databasePane=new TabPage("Database");
        var buttons=new FlowLayoutPanel {Dock=DockStyle.Top,Height=40,Padding=new Padding(4),AutoScroll=true,WrapContents=false};
        ButtonLabel(inspectBindings,"Inspect");ButtonLabel(previousBindings,"Previous");ButtonLabel(nextBindings,"Next");
        inspectBindings.AccessibleName="Inspect stored engineering inputs without running";
        previousBindings.AccessibleName="Previous page of stored inputs";
        nextBindings.AccessibleName="Next page of stored inputs";
        bindingInfo.AutoSize=true;bindingInfo.Padding=new Padding(4,6,0,0);
        buttons.Controls.AddRange(new Control[]{inspectBindings,previousBindings,nextBindings,bindingInfo});

        var split=new SplitContainer {Dock=DockStyle.Fill,FixedPanel=FixedPanel.Panel1,SplitterWidth=5};
        split.Size=new Size(900,250);split.Panel1MinSize=120;split.Panel2MinSize=130;split.SplitterDistance=410;
        bindingList.Dock=DockStyle.Fill;bindingList.View=View.Details;
        bindingList.FullRowSelect=true;bindingList.MultiSelect=false;bindingList.HideSelection=false;
        bindingList.AccessibleName="Stored bindings, values, and review status";
        bindingList.Columns.Add("Alias",77);bindingList.Columns.Add("Exact revision",105);
        bindingList.Columns.Add("Value",69);bindingList.Columns.Add("Unit",54);bindingList.Columns.Add("Review",83);
        split.Panel1.Controls.Add(bindingList);
        ConfigureText(bindingDetail,true);
        bindingDetail.WordWrap=true;bindingDetail.ScrollBars=ScrollBars.Vertical;
        bindingDetail.AccessibleName="Selected binding provenance and conditions";
        split.Panel2.Controls.Add(bindingDetail);
        databasePane.Controls.Add(split);databasePane.Controls.Add(buttons);
        tabs.TabPages.Add(databasePane);
        inspectBindings.Click+=async (s,e)=>await Ui(()=>LoadBindings(0),true);
        previousBindings.Click+=async (s,e)=>{
            var page=CurrentBindings(Active);
            if(page!=null&&page.Offset>0)await Ui(()=>LoadBindings(page.Offset-page.Limit),true);
        };
        nextBindings.Click+=async (s,e)=>{
            var page=CurrentBindings(Active);
            if(page!=null&&page.Offset+page.Limit<page.Total)await Ui(()=>LoadBindings(page.Offset+page.Limit),true);
        };
        bindingList.SelectedIndexChanged+=(s,e)=>{
            if(bindingRender)return;
            Active.SelectedBinding=bindingList.SelectedIndices.Count==1?bindingList.SelectedIndices[0]:-1;
            ShowBindingDetail(Active);
        };
        PresentBindings(Active);
    }

    private static BindingPage CurrentBindings(DocumentTab doc)
    {
        var page=doc.StoredBindings;
        return page!=null&&page.Revision==doc.Revision&&!HasUnsaved(doc)?page:null;
    }

    private void InvalidateBindings(DocumentTab doc)
    {
        doc.StoredBindings=null;doc.BindingNote=null;doc.SelectedBinding=-1;
        if(doc==Active)PresentBindings(doc);
    }

    private void RefreshBindingControls(DocumentTab doc)
    {
        bool ready=!busy&&doc.Path!=null&&!doc.IsScript&&!HasUnsaved(doc);
        var page=CurrentBindings(doc);
        inspectBindings.Enabled=ready;
        previousBindings.Enabled=ready&&page!=null&&page.Offset>0;
        nextBindings.Enabled=ready&&page!=null&&page.Offset+page.Limit<page.Total;
    }

    private async Task LoadBindings(int offset)
    {
        var doc=Active;
        if(doc.Path==null||doc.IsScript||HasUnsaved(doc))return;
        long revision=doc.Revision;
        doc.StoredBindings=null;doc.BindingNote="Reading the frozen engineering inputs...";
        doc.SelectedBinding=-1;
        resultPages.SelectedTab=databasePane;
        PresentBindings(doc);
        try
        {
            var result=await engine.Request(new[]{"session-bindings",offset.ToString(CultureInfo.InvariantCulture)},doc.Snapshot);
            if(!OpenRevision(doc,revision)||HasUnsaved(doc))return;
            doc.StoredBindings=BindingPage.Read(result,revision,offset);
            doc.SelectedBinding=doc.StoredBindings.Items.Count>0?0:-1;
            doc.BindingNote=null;
        }
        catch(Exception error)
        {
            if(OpenRevision(doc,revision))doc.BindingNote="Inspection did not complete: "+error.GetBaseException().Message;
        }
        finally
        {
            if(doc==Active)PresentBindings(doc);
        }
    }

    private void ShowBindingDetail(DocumentTab doc)
    {
        var page=CurrentBindings(doc);
        if(doc.Path==null)bindingDetail.Text="Open a project first.";
        else if(HasUnsaved(doc))bindingDetail.Text="Unsaved project. Save As and reopen it before inspecting stored bindings.";
        else if(doc.BindingNote!=null)bindingDetail.Text=doc.BindingNote;
        else if(page==null)bindingDetail.Text="Inspect the saved input records without running a model.";
        else if(page.Origin=="none")bindingDetail.Text="Signal graphs have no versioned database bindings in this format.";
        else if(page.Items.Count==0)bindingDetail.Text="This saved model uses no stored input records.";
        else if(doc.SelectedBinding>=0&&doc.SelectedBinding<page.Items.Count)bindingDetail.Text=page.Items[doc.SelectedBinding].Detail();
        else bindingDetail.Text="Select a row to inspect its exact stored metadata.";
    }

    private void PresentBindings(DocumentTab doc)
    {
        var page=CurrentBindings(doc);
        bindingRender=true;
        bindingList.BeginUpdate();
        try
        {
            bindingList.Items.Clear();bindingInfo.Text="";
            if(page!=null)
            {
                bindingInfo.Text=page.Total==0?"No bound inputs":
                    (page.Offset+1)+"-"+(page.Offset+page.Items.Count)+" of "+page.Total+" stored uses";
                for(int i=0;i<page.Items.Count;i++)
                {
                    var value=page.Items[i];
                    var row=new ListViewItem(new[]{value.Alias,value.Record??value.Input+" (legacy)",value.Value,value.Unit,value.Review??"not stored"});
                    row.Tag=value.Severity;
                    row.ForeColor=BindingColor(value.Severity);
                    bindingList.Items.Add(row);
                    if(i==doc.SelectedBinding)row.Selected=true;
                }
            }
        }
        finally {bindingList.EndUpdate();bindingRender=false;}
        ShowBindingDetail(doc);
        RefreshBindingControls(doc);
    }
}

