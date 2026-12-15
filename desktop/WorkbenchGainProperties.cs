using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private const int GainGraphBytes=256*1024;
    private sealed class GainRow
    {
        internal string Id,Literal,Unit,Input,Output;
        internal int Start,End,Line,Column;
        internal bool Editable;

        private static string Field(IDictionary<string,object> data,string key,int max)
        {
            string value=data[key] as string;
            if(String.IsNullOrEmpty(value)||value.Length>max)throw new InvalidDataException("Invalid gain property "+key);
            return value;
        }
        private static int ByteField(IDictionary<string,object> data,string key)
        {
            var value=data[key];
            if(!(value is int)||(int)value<0||(int)value>GainGraphBytes)
                throw new InvalidDataException("Invalid Gain position.");
            return (int)value;
        }
        internal static GainRow Decode(object raw)
        {
            var item=JsonView.Map(raw);
            var row=new GainRow{Id=Field(item,"id",48),Literal=Field(item,"literal",4096),Unit=Field(item,"unit",4096),
                Output=Field(item,"output_unit",4096), Input=item["input_unit"]==null?null:Field(item,"input_unit",4096),
                Start=ByteField(item,"start_byte"),End=ByteField(item,"end_byte"),
                Line=ByteField(item,"line"),Column=ByteField(item,"column"),Editable=(bool)item["editable"]};
            if(row.End<=row.Start||row.Line==0||row.Column==0)throw new InvalidDataException("Invalid Gain source range.");
            return row;
        }
        internal bool Same(GainRow value)
        {
            return Start==value.Start&&End==value.End&&Line==value.Line&&Column==value.Column&&Id==value.Id&&Literal==value.Literal&&
                Unit==value.Unit&&Input==value.Input&&Output==value.Output&&Editable==value.Editable;
        }
    }

    private sealed class GainPage
    {
        internal long Revision;
        internal bool Editable;
        internal string Reason;
        internal List<GainRow> Rows;
        internal static GainPage Decode(IDictionary<string,object> reply,long revision)
        {
            var items=JsonView.List(reply["items"]);
            if(items.Count>512)throw new InvalidDataException("Too many Gain properties.");
            var rows=new List<GainRow>();
            var ids=new HashSet<string>(StringComparer.Ordinal);
            foreach(object value in items)
            {
                var row=GainRow.Decode(value);
                if(!ids.Add(row.Id))throw new InvalidDataException("Ambiguous Gain property identity.");
                rows.Add(row);
            }
            return new GainPage{Revision=revision,Rows=rows,Editable=(bool)reply["editable"],Reason=(string)reply["reason"]};
        }
    }

    private sealed class GainRequest : IDisposable
    {
        internal readonly DocumentTab Owner;
        internal readonly string Source,Note;
        internal readonly long Revision;
        internal readonly int Caret,Selection;
        internal readonly IntPtr Handle;
        internal readonly CancellationTokenSource Cancel=new CancellationTokenSource();
        internal GainRequest(DocumentTab doc,string note)
        {
            Owner=doc;Revision=doc.Revision;Source=doc.Editor.Text;Note=note;
            Caret=doc.Editor.SelectionStart;Selection=doc.Editor.SelectionLength;Handle=doc.Editor.Handle;
        }
        public void Dispose(){Cancel.Dispose();}
    }

    private TabPage gainPage;
    private readonly ListView gainList=new ListView();
    private readonly TextBox gainFactor=new TextBox();
    private readonly Label gainLocation=new Label(),gainFactorLabel=new Label();
    private readonly TextBox gainStatus=new TextBox();
    private readonly Button loadGains=new Button(),goToGain=new Button(),applyGain=new Button(),cancelGain=new Button();
    private GainRequest pendingGain;
    private bool renderingGains;

    private void InstallGainProperties(TabControl tabs)
    {
        gainPage=new TabPage("Gain properties");
        var actions=new FlowLayoutPanel{Dock=DockStyle.Top,Height=40,Padding=new Padding(4),WrapContents=false,AutoScroll=true};
        ButtonLabel(loadGains,"Inspect Gains");ButtonLabel(goToGain,"Go to factor");ButtonLabel(cancelGain,"Cancel");
        actions.Controls.AddRange(new Control[]{loadGains,goToGain,cancelGain});
        gainList.Dock=DockStyle.Fill;gainList.View=View.Details;gainList.FullRowSelect=true;gainList.MultiSelect=false;
        gainList.HideSelection=false;gainList.AccessibleName="Actual Gain blocks in the current signal graph";
        gainList.Columns.Add("Block",135);
        gainList.Columns.Add("Factor",105);
        gainList.Columns.Add("Factor unit",90);
        gainList.Columns.Add("Output unit",95);
        gainList.Columns.Add("Input unit (known)",130);
        var editor=new FlowLayoutPanel{Dock=DockStyle.Bottom,Height=40,Padding=new Padding(4),WrapContents=false,AutoScroll=true};
        gainFactorLabel.AutoSize=true;gainFactorLabel.Padding=new Padding(3,5,0,0);
        gainFactor.Width=112;gainFactor.MaxLength=64;gainFactor.AccessibleName="New finite Gain factor";
        ButtonLabel(applyGain,"Apply to draft");
        gainLocation.AutoSize=true;gainLocation.Padding=new Padding(4,6,0,0);
        editor.Controls.AddRange(new Control[]{gainFactorLabel,gainFactor,applyGain,gainLocation});
        ConfigureText(gainStatus,true);
        gainStatus.Dock=DockStyle.Bottom;gainStatus.Height=50;gainStatus.WordWrap=true;gainStatus.ScrollBars=ScrollBars.Vertical;
        gainPage.Controls.Add(gainList);gainPage.Controls.Add(editor);gainPage.Controls.Add(gainStatus);gainPage.Controls.Add(actions);
        tabs.TabPages.Add(gainPage);
        loadGains.Click+=async(s,e)=>await Ui(InspectGainProperties,true);
        applyGain.Click+=async(s,e)=>await Ui(ApplyGainProperty,true);
        goToGain.Click+=(s,e)=>GoToGainProperty();
        cancelGain.Click+=(s,e)=>{if(pendingGain!=null&&pendingGain.Owner==Active)pendingGain.Cancel.Cancel();};
        gainList.SelectedIndexChanged+=(s,e)=>{
            if(renderingGains)return;
            var row=SelectedGainListRow();
            Active.GainSelection=row==null?null:row.Id;
            Active.GainMessage=null;
            ShowGainSelection(Active);
        };
        gainFactor.KeyDown+=(s,e)=>{
            if(e.KeyCode==Keys.Enter&&applyGain.Enabled){e.SuppressKeyPress=true;applyGain.PerformClick();}
        };
        Disposed+=(s,e)=>{if(pendingGain!=null)pendingGain.Cancel.Cancel();};
        Translate(gainPage,"Gain properties","增益属性");
        Translate(loadGains,"Inspect Gains","检查增益");
        Translate(goToGain,"Go to factor","定位系数");
        Translate(cancelGain,"Cancel","取消");
        Translate(applyGain,"Apply to draft","应用到草稿");
        Translate(gainFactorLabel,"New factor:","新系数：");
        TranslateAccessible(gainFactor,"New finite Gain factor","输入新的有限增益系数");
        TranslateAccessible(gainList,"Actual Gain blocks in the current signal graph","当前信号图中实际存在的增益块");
        TranslateHeaders(gainList,new[]{"Block","Factor","Factor unit","Output unit","Input unit (known)"},
            new[]{"块","系数","系数单位","输出单位","已知输入单位"});
        PresentGainProperties(Active);
    }

    private bool SupportsGainProperties(DocumentTab doc)
    {
        return doc.NativeCanvas==null&&doc.Path!=null&&doc.IsGraph&&doc.WorkspacePatch==null;
    }

    private static GainPage CurrentGains(DocumentTab doc)
    {
        return doc.Gains!=null&&doc.Gains.Revision==doc.Revision?doc.Gains:null;
    }

    private GainRow SelectedGainListRow()
    {
        return gainList.SelectedItems.Count==1?(GainRow)gainList.SelectedItems[0].Tag:null;
    }

    private GainRow SelectedGain(DocumentTab doc)
    {
        var page=CurrentGains(doc);
        return doc==Active&&page!=null?page.Rows.Find(r=>r.Id==doc.GainSelection):null;
    }

    private void RefreshGainControls()
    {
        var doc=Active;
        var row=SelectedGain(doc);
        var page=CurrentGains(doc);
        bool ready=!busy&&pendingGain==null&&SupportsGainProperties(doc);
        loadGains.Enabled=ready;
        gainList.Enabled=ready;
        goToGain.Enabled=ready&&row!=null;
        gainFactor.Enabled=ready&&page!=null&&page.Editable&&row!=null&&row.Editable&&!doc.Editor.ImeComposing;
        applyGain.Enabled=gainFactor.Enabled;
        cancelGain.Enabled=pendingGain!=null&&pendingGain.Owner==doc&&!pendingGain.Cancel.IsCancellationRequested;
    }

    private void ShowGainSelection(DocumentTab doc)
    {
        var row=SelectedGain(doc);
        var page=CurrentGains(doc);
        gainFactor.Text=row!=null&&row.Editable?row.Literal:"";
        gainLocation.Text=row==null?"":Caption("Line ","行 ")+row.Line.ToString(CultureInfo.InvariantCulture)+
            Caption(", column ","，列 ")+row.Column.ToString(CultureInfo.InvariantCulture);
        if(doc.GainMessage!=null)gainStatus.Text=doc.GainMessage;
        else if(!SupportsGainProperties(doc))gainStatus.Text=Caption("Open a signal graph without a staged matrix change.","打开没有暂存矩阵修改的信号图。");
        else if(page==null)gainStatus.Text=Caption("Inspect the current source draft. No model will be run or written.","检查当前源草稿。不会运行或保存模型。");
        else if(!page.Editable)gainStatus.Text=page.Reason??Caption("These gains are read-only.","这些增益仅供查看。");
        else if(page.Rows.Count==0)gainStatus.Text=Caption("The compiled draft has no Gain blocks.","已编译草稿没有增益块。");
        else if(row!=null&&!row.Editable)gainStatus.Text=Caption("This exact factor is outside the supported literal editor.","该系数不在这个字面量编辑器的支持范围内。");
        else gainStatus.Text=Caption("Select a Gain. Apply changes one token in this source draft only.","选择一个增益块。应用只更改当前源草稿的一个词元。");
        RefreshGainControls();
    }

    private void PresentGainProperties(DocumentTab doc)
    {
        if(pendingGain!=null&&pendingGain.Owner!=doc)pendingGain.Cancel.Cancel();
        renderingGains=true;gainList.BeginUpdate();
        try
        {
            gainList.Items.Clear();
            var page=CurrentGains(doc);
            if(page!=null)
            {
                foreach(var row in page.Rows)
                {
                    var item=new ListViewItem(new[]{row.Id,row.Literal,row.Unit,row.Output,row.Input??"—"}){Tag=row};
                    gainList.Items.Add(item);
                    item.Selected=row.Id==doc.GainSelection;
                }
            }
        }
        finally{gainList.EndUpdate();renderingGains=false;}
        ShowGainSelection(doc);
    }

    private void GainNote(DocumentTab doc,string text)
    {
        doc.GainMessage=text;
        if(doc==Active)gainStatus.Text=text;
    }

    private void InvalidateGainProperties(DocumentTab doc)
    {
        doc.Gains=null;doc.GainSelection=null;doc.GainMessage=null;
        if(pendingGain!=null&&pendingGain.Owner==doc)pendingGain.Cancel.Cancel();
        if(doc==Active)PresentGainProperties(doc);
    }

    private bool LiveGainRequest(GainRequest request)
    {
        return pendingGain==request&&!request.Cancel.IsCancellationRequested&&request.Owner==Active&&
            OpenRevision(request.Owner,request.Revision)&&SupportsGainProperties(request.Owner)&&
            request.Owner.Editor.IsHandleCreated&&request.Owner.Editor.Handle==request.Handle;
    }

    private async Task<IDictionary<string,object>> RequestGain(GainRequest query,string operation,string[] args)
    {
        if(engine.Utf8.GetByteCount(query.Source)>GainGraphBytes)throw new InvalidDataException("Graph source exceeds 256 KiB.");
        var doc=query.Owner;
        string framed=doc.SnapshotBytes.ToString(CultureInfo.InvariantCulture)+"\n"+doc.Snapshot+query.Source;
        var reply=await engine.Request(args,framed,query.Cancel.Token);
        if(!LiveGainRequest(query))return null;
        var data=JsonView.Parse(reply.Text);
        if(!Object.Equals(data["schema"],1)||!Object.Equals(data["operation"],operation))
            throw new InvalidDataException("Unexpected gain properties response. Keep the desktop and Rust engine builds together.");
        if(reply.Code==2&&Object.Equals(data["status"],"invalid"))
            throw new InvalidDataException((string)data["message"]);
        if(reply.Code!=0||!Object.Equals(data["status"],"ok"))throw new InvalidDataException("Gain request was not verified.");
        return data;
    }

    private GainRequest BeginGainRequest(DocumentTab doc,string note)
    {
        if(pendingGain!=null||!SupportsGainProperties(doc))return null;
        var request=new GainRequest(doc,note);
        pendingGain=request;
        GainNote(doc,note);
        RefreshGainControls();
        return request;
    }

    private void EndGainRequest(GainRequest request)
    {
        if(pendingGain==request)pendingGain=null;
        if(request.Cancel.IsCancellationRequested&&OpenRevision(request.Owner,request.Revision)&&request.Owner.GainMessage==request.Note)
            GainNote(request.Owner,Caption("Gain request canceled. Nothing was applied.","已取消增益请求，未应用修改。"));
        request.Dispose();
        if(!Disposing&&!IsDisposed)RefreshGainControls();
    }

    private async Task InspectGainProperties()
    {
        var doc=Active;
        var request=BeginGainRequest(doc,Caption("Compiling the current signal graph…","正在编译当前信号图…"));
        if(request==null)return;
        try
        {
            var reply=await RequestGain(request,"graph-gains",new[]{"session-gains"});
            if(reply==null||!LiveGainRequest(request))return;
            doc.Gains=GainPage.Decode(reply,request.Revision);doc.GainMessage=null;
            if(doc.GainSelection==null||!doc.Gains.Rows.Exists(row=>row.Id==doc.GainSelection))
            {
                if(doc.Gains.Rows.Count!=0)doc.GainSelection=doc.Gains.Rows[0].Id;
                else doc.GainSelection=null;
            }
            PresentGainProperties(doc);
        }
        catch(OperationCanceledException)
        {
            if(Active==doc&&OpenRevision(doc,request.Revision))GainNote(doc,Caption("Gain inspection canceled.","已取消增益检查。"));
        }
        catch(Exception error)
        {
            if(LiveGainRequest(request))GainNote(doc,Caption("Could not inspect: ","无法检查：")+error.GetBaseException().Message);
        }
        finally{EndGainRequest(request);}
    }

    private int GainUtf16Start(string raw,GainRow row)
    {
        var bytes=engine.Utf8.GetBytes(raw);
        if(row.End>bytes.Length)throw new InvalidDataException("Gain source range exceeds the draft.");
        int start=engine.Utf8.GetCharCount(bytes,0,row.Start);
        var exact=engine.Utf8.GetString(bytes,row.Start,row.End-row.Start);
        if(!String.Equals(exact,row.Literal,StringComparison.Ordinal)||
            !String.Equals(raw.Substring(start,exact.Length),row.Literal,StringComparison.Ordinal))
            throw new InvalidDataException("Gain source range no longer matches the exact literal.");
        return start;
    }

    private void GoToGainProperty()
    {
        var doc=Active;
        var row=SelectedGain(doc);
        if(busy||row==null||!SupportsGainProperties(doc)||doc.Editor.ImeComposing)return;
        try
        {
            int start=GainUtf16Start(doc.Editor.Text,row);
            doc.Editor.Focus();doc.Editor.Select(start,row.Literal.Length);doc.Editor.ScrollToCaret();
        }
        catch(Exception error){GainNote(doc,Caption("Could not locate: ","无法定位：")+error.GetBaseException().Message);}
    }

    private static int ShiftedPosition(int offset,int start,int oldLength,int newLength)
    {
        if(offset<=start)return offset;
        if(offset>=start+oldLength)return offset+newLength-oldLength;
        return start+Math.Min(offset-start,newLength);
    }

    private async Task ApplyGainProperty()
    {
        var doc=Active;
        var row=SelectedGain(doc);
        var page=CurrentGains(doc);
        if(!SupportsGainProperties(doc)||page==null||!page.Editable||row==null||!row.Editable||
            doc.Editor.ReadOnly||doc.Editor.ImeComposing)return;
        string value=gainFactor.Text;
        if(value.Length>64||value.IndexOf('\0')>=0)
        {
            GainNote(doc,Caption("Enter one finite ASCII decimal (up to 64 characters).","输入单个有限 ASCII 十进制数（最多 64 字符）。"));
            return;
        }
        var request=BeginGainRequest(doc,Caption("Validating this single Gain change…","正在验证这一处增益修改…"));
        if(request==null)return;
        try
        {
            var reply=await RequestGain(request,"graph-gain-edit",new[]{"session-gain-edit",row.Id,row.Literal,value});
            if(reply==null||!LiveGainRequest(request))return;
            var approved=GainRow.Decode(reply["target"]);
            bool changed=value!=row.Literal;
            if(!approved.Same(row)||!Object.Equals(reply["replacement"],value)||!Object.Equals(reply["changed"],changed))
                throw new InvalidDataException("Gain verification did not match the selected factor.");
            if(row!=SelectedGain(doc)||doc.Editor.ReadOnly||doc.Editor.ImeComposing||
                doc.Editor.SelectionStart!=request.Caret||doc.Editor.SelectionLength!=request.Selection||
                !String.Equals(request.Source,doc.Editor.Text,StringComparison.Ordinal))
            {
                GainNote(doc,Caption("The source selection changed. Nothing was applied.","源码选区已改变，未应用修改。"));
                return;
            }
            if(!changed)
            {
                GainNote(doc,Caption("Factor already matches. Nothing changed.","系数未变，未修改草稿。"));
                return;
            }
            int start=GainUtf16Start(request.Source,approved);
            string expected=request.Source.Substring(0,start)+value+request.Source.Substring(start+approved.Literal.Length);
            int left=ShiftedPosition(request.Caret,start,approved.Literal.Length,value.Length);
            int right=ShiftedPosition(request.Caret+request.Selection,start,approved.Literal.Length,value.Length);
            pendingGain=null; // subsequent native TextChanged is a new revision, not a canceled verification
            doc.Editor.Select(start,approved.Literal.Length);
            ReplaceForCompletion(doc.Editor.Handle,0x00c2,new IntPtr(1),value);
            if(!String.Equals(doc.Editor.Text,expected,StringComparison.Ordinal))
            {
                if(doc.Editor.Text!=request.Source&&doc.Editor.CanUndoSource)doc.Editor.UndoSource();
                GainNote(doc,doc.Editor.Text==request.Source?
                    Caption("Native edit did not match; the source is unchanged.","原生编辑不匹配，源码未改变。"):
                    Caption("Unexpected native editor result. Review the draft before saving.","原生编辑器结果异常，保存前请检查草稿。"));
                return;
            }
            doc.Editor.Select(left,right-left);
            GainNote(doc,Caption("Applied to the source draft. Undo or Save As. Inspect again to edit its new revision.",
                "已应用到源草稿。可撤销或另存为；检查新修订后可再次编辑。"));
        }
        catch(OperationCanceledException)
        {
            if(Active==doc&&OpenRevision(doc,request.Revision))GainNote(doc,Caption("Gain edit canceled. Nothing was applied.","已取消增益修改，未应用到草稿。"));
        }
        catch(Exception error)
        {
            if(LiveGainRequest(request))GainNote(doc,Caption("Not applied: ","未应用：")+error.GetBaseException().Message);
        }
        finally{EndGainRequest(request);}
    }
}
