using System;
using System.Collections;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Web.Script.Serialization;

internal sealed class CanvasHierarchyFrame
{
    internal sealed class Identity
    {
        internal readonly uint Handle,Scope,Id,Definition;
        internal readonly bool Instance;
        internal Identity(uint handle,uint scope,uint id,uint definition,bool instance)
        {Handle=handle;Scope=scope;Id=id;Definition=definition;Instance=instance;}
    }

    internal sealed class TypedAlias
    {
        internal readonly uint Instance,Definition,Node;
        internal readonly ushort Slot,Alias,Port;
        internal readonly bool Output;
        internal readonly string Kind;
        internal readonly int Width;
        internal readonly ReadOnlyCollection<int> Dimension;
        internal TypedAlias(uint instance,uint definition,uint node,ushort slot,ushort alias,ushort port,
            bool output,string kind,int width,int[] dimension)
        {
            Instance=instance;Definition=definition;Node=node;Slot=slot;Alias=alias;Port=port;
            Output=output;Kind=kind;Width=width;Dimension=Array.AsReadOnly(dimension);
        }
    }

    private static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    private static readonly HashSet<string> Kinds=new HashSet<string>(new[]{"Ordinary","AbsoluteTemperature",
        "Angle","AngularSpeed","Frequency","Boolean"},StringComparer.Ordinal);
    private const string Header="ruat-graph-document 2\n";
    private readonly Dictionary<uint,Identity> ids;
    private readonly Dictionary<uint,uint> instances;
    internal readonly ReadOnlyCollection<TypedAlias> Aliases;
    internal readonly ReadOnlyCollection<CanvasWaveChannel> Channels;
    internal readonly CanvasLayout Layout;
    internal readonly uint Revision,Scope;
    internal readonly bool Undo,Redo;
    internal readonly string GuidText,Text,Digest,RootSource,Dt,End,Solver;

    private CanvasHierarchyFrame(uint revision,uint scope,string guid,string text,string root,string dt,string end,string solver,
        bool undo,bool redo,Dictionary<uint,Identity> identities,Dictionary<uint,uint> known,CanvasLayout layout,
        TypedAlias[] aliases,CanvasWaveChannel[] channels)
    {
        Revision=revision;Scope=scope;GuidText=guid;Text=text;RootSource=root;Dt=dt;End=end;Solver=solver;
        Undo=undo;Redo=redo;ids=identities;instances=known;Layout=layout;
        Aliases=Array.AsReadOnly(aliases);Channels=Array.AsReadOnly(channels);
        using(var sha=SHA256.Create())Digest=BitConverter.ToString(sha.ComputeHash(Utf8.GetBytes(text))).Replace("-","");
    }

    internal Identity Find(uint handle) { Identity value; return ids.TryGetValue(handle,out value)?value:null; }
    internal bool KnowsInstance(uint instance) {return instances.ContainsKey(instance);}
    internal uint DefinitionFor(uint instance) {return instances[instance];}

    internal static CanvasHierarchyFrame Decode(CanvasWorkerReply reply,string expectedText,uint expectedRevision,uint expectedScope)
    {
        if(!reply.IsOk||Utf8.GetByteCount(reply.Json)>2*1024*1024)
            throw Invalid("bounded v2 frame required");
        var top=JsonView.Parse(reply.Json);
        if(top.Count!=16||U(top,"schema",1,1)!=1)throw Invalid("invalid schema");
        uint revision=U(top,"revision",1),scope=U(top,"scope",0);
        if(revision!=expectedRevision||scope!=expectedScope)throw Invalid("wrong frame owner or revision");
        string guid=S(top,"guid",36),text=S(top,"text",CanvasWorker.GraphDocumentLimit);
        Guid normalized;
        if(!Guid.TryParseExact(guid,"D",out normalized)||normalized==Guid.Empty||
            !String.Equals(normalized.ToString("D"),guid,StringComparison.Ordinal)||
            !text.StartsWith(Header+"canvas "+guid+"\n",StringComparison.Ordinal)||
            Utf8.GetByteCount(text)>CanvasWorker.GraphDocumentLimit||
            !String.Equals(text,expectedText,StringComparison.Ordinal))
            throw Invalid("v2 source and confirmed document do not match");
        string root=S(top,"rootSource",256*1024);
        if(!root.StartsWith("ruat-graph 1\n",StringComparison.Ordinal)||Utf8.GetByteCount(root)>256*1024)
            throw Invalid("invalid authoritative root projection");
        var auth=new Dictionary<uint,uint>();
        var definitions=new HashSet<uint>();
        foreach(var value in Many(top,"instances",64))
        {
            var d=M(value,2);uint id=U(d,"instance",1),definition=U(d,"definition",1);
            if(auth.ContainsKey(id))throw Invalid("duplicate instance");
            auth.Add(id,definition);definitions.Add(definition);
        }
        if(auth.Count==0||definitions.Count>32||scope!=0&&!auth.ContainsKey(scope))
            throw Invalid("unowned scope");
        var serializer=new JavaScriptSerializer {MaxJsonLength=2*1024*1024,RecursionLimit=32};
        var scene=CanvasScene.Decode(serializer.Serialize(M(Field(top,"scene"),6)));
        var byHandle=new Dictionary<uint,Identity>();
        var declared=new HashSet<string>(StringComparer.Ordinal);
        uint expected=1;
        foreach(var value in Many(top,"identities",CanvasScene.MaxNodes))
        {
            var d=M(value,5);
            uint handle=U(d,"handle",1),owner=U(d,"scope",0),id=U(d,"id",1),definition=U(d,"definition",0);
            string kind=S(d,"kind",9);
            uint declaredDefinition;
            bool instance=kind=="instance";
            if(handle!=expected++||owner!=scope||kind!="primitive"&&!instance||
                instance&&(scope!=0||!auth.TryGetValue(id,out declaredDefinition)||declaredDefinition!=definition)||
                !instance&&definition!=0||!declared.Add(kind+"/"+N(id)))
                throw Invalid("bad scoped identity");
            byHandle.Add(handle,new Identity(handle,scope,id,definition,instance));
        }
        if(byHandle.Count!=scene.Nodes.Count||byHandle.Values.Count(i=>i.Instance)!=(scope==0?auth.Count:0))
            throw Invalid("structural handles do not cover the native scene");
        var nodes=scene.Nodes.ToDictionary(n=>n.Id);
        foreach(var node in scene.Nodes)
        {
            Identity id;
            if(!byHandle.TryGetValue(node.Id,out id)||node.Inputs<0||node.Outputs<0||
                id.Instance&&(node.Kind!="subsystem"||node.Inputs>32||node.Outputs>32)||
                !id.Instance&&node.Kind=="subsystem")throw Invalid("scene shape does not match typed identity");
        }
        foreach(var wire in scene.Wires)
            if(nodes[wire.From].Outputs<=wire.Output||nodes[wire.To].Inputs<=wire.Input)
                throw Invalid("wire slot outside authoritative port shape");
        var aliases=new List<TypedAlias>();
        var aliasCount=new Dictionary<string,int>(StringComparer.Ordinal);
        var aliasIds=new HashSet<string>(StringComparer.Ordinal);
        foreach(var value in Many(top,"aliases",64*64))
        {
            var a=M(value,10);
            uint instance=U(a,"instance",1),def=U(a,"definition",1),node=U(a,"node",1);
            uint linked;
            if(!auth.TryGetValue(instance,out linked)||def!=linked||scope!=0&&scope!=instance)
                throw Invalid("typed alias has wrong owner");
            string side=S(a,"side",6),kind=S(a,"kind",32);
            if(side!="input"&&side!="output"||!Kinds.Contains(kind))throw Invalid("invalid typed direction or quantity");
            ushort slot=(ushort)U(a,"slot",0,31),alias=(ushort)U(a,"alias",0,UInt16.MaxValue);
            ushort port=(ushort)U(a,"port",0,UInt16.MaxValue);
            var exponents=Many(a,"dimension",7).Cast<object>().Select(e=>(int)I(e,Int16.MinValue,Int16.MaxValue)).ToArray();
            if(exponents.Length!=7)throw Invalid("invalid SI dimensions");
            var key=N(instance)+"/"+side;
            int next;aliasCount.TryGetValue(key,out next);
            if(slot!=next||!aliasIds.Add(key+"/"+N(alias)))throw Invalid("duplicate typed alias or slot");
            aliasCount[key]=next+1;
            if(scope!=0)
            {
                var endpoint=byHandle.Values.SingleOrDefault(i=>!i.Instance&&i.Id==node);
                if(endpoint==null)throw Invalid("typed alias endpoint is not in this definition");
                var real=nodes[endpoint.Handle];
                if(port>=(side=="input"?real.Inputs:real.Outputs))throw Invalid("typed alias endpoint outside port shape");
            }
            aliases.Add(new TypedAlias(instance,def,node,slot,alias,port,side=="output",kind,(int)U(a,"width",1,4096),exponents));
        }
        foreach(var pair in auth)
        {
            if(scope!=0&&scope!=pair.Key)continue;
            int ins,outs;
            if(!aliasCount.TryGetValue(N(pair.Key)+"/input",out ins)||!aliasCount.TryGetValue(N(pair.Key)+"/output",out outs))
                throw Invalid("missing typed boundary");
            if(scope==0)
            {
                var node=nodes[byHandle.Values.Single(i=>i.Instance&&i.Id==pair.Key).Handle];
                if(ins!=node.Inputs||outs!=node.Outputs)throw Invalid("typed aliases do not fit the displayed block");
            }
        }
        var names=new HashSet<string>(StringComparer.Ordinal);
        var channels=Many(top,"channels",CanvasWaveReader.MaxChannels).Cast<object>().Select(value=>{
            var row=M(value,2);var key=S(row,"name",48);
            if(!names.Add(key))throw Invalid("duplicate authoritative Scope channel");
            return new CanvasWaveChannel(key,S(row,"unit",96));
        }).ToArray();
        if(channels.Length==0)throw Invalid("no authoritative root channels");
        return new CanvasHierarchyFrame(revision,scope,guid,text,root,S(top,"dt",8192,true),S(top,"end",8192,true),S(top,"solver",8192,true),
            B(top,"undo"),B(top,"redo"),byHandle,auth,new CanvasLayout(scene),aliases.ToArray(),channels);
    }

    // No source compiled in .NET. The worker's checked projection and exact
    // v2 bytes must agree across scope replies; navigation never mutates them.
    internal void RequireSameAuthority(CanvasHierarchyFrame other,bool sameText)
    {
        if(other==null||!String.Equals(GuidText,other.GuidText,StringComparison.Ordinal)||
            !String.Equals(RootSource,other.RootSource,StringComparison.Ordinal)||
            Dt!=other.Dt||End!=other.End||Solver!=other.Solver||
            instances.Count!=other.instances.Count||instances.Any(p=>!other.KnowsInstance(p.Key)||other.DefinitionFor(p.Key)!=p.Value)||
            Channels.Count!=other.Channels.Count||Channels.Where((p,i)=>!p.Matches(other.Channels[i])).Any()||
            sameText&&(Revision!=other.Revision||Digest!=other.Digest||Text!=other.Text||Undo!=other.Undo||Redo!=other.Redo))
            throw Invalid("same-document verified root identity changed");
    }

    internal void RequireMove(CanvasHierarchyFrame after,uint handle,int x,int y,int grid)
    {
        RequireSameAuthority(after,false);
        if(after.Scope!=Scope||after.Digest==Digest||after.Text==Text||after.Layout.Source.Nodes.Count!=Layout.Source.Nodes.Count||
            after.Layout.Source.Wires.Count!=Layout.Source.Wires.Count||after.Aliases.Count!=Aliases.Count)
            throw Invalid("layout-only receipt crossed a document or topology boundary");
        var scene=Layout.Source;
        for(int i=0;i<scene.Nodes.Count;i++)
        {
            var a=scene.Nodes[i];var b=after.Layout.Source.Nodes[i];
            var one=Find(a.Id);var two=after.Find(b.Id);
            if(a.Id!=b.Id||one.Id!=two.Id||one.Instance!=two.Instance||one.Definition!=two.Definition||
                a.Name!=b.Name||a.Kind!=b.Kind||a.Unit!=b.Unit||a.Args!=b.Args||a.Inputs!=b.Inputs||a.Outputs!=b.Outputs||
                b.X!=(a.Id==handle?Snap(x,grid):a.X)||b.Y!=(a.Id==handle?Snap(y,grid):a.Y))
                throw Invalid("move changed a non-requested node field");
        }
        for(int i=0;i<scene.Wires.Count;i++)
        {
            var a=scene.Wires[i];var b=after.Layout.Source.Wires[i];
            if(a.Id!=b.Id||a.From!=b.From||a.To!=b.To||a.Input!=b.Input||a.Output!=b.Output)
                throw Invalid("move changed an unrelated wire");
        }
        for(int i=0;i<Aliases.Count;i++)
        {
            var a=Aliases[i];var b=after.Aliases[i];
            if(a.Instance!=b.Instance||a.Definition!=b.Definition||a.Node!=b.Node||a.Slot!=b.Slot||
                a.Alias!=b.Alias||a.Port!=b.Port||a.Output!=b.Output||a.Kind!=b.Kind||a.Width!=b.Width||
                !a.Dimension.SequenceEqual(b.Dimension))throw Invalid("move changed a typed boundary");
        }
    }

    internal sealed class AuthoringWire
    {
        internal readonly uint Id,From,To;
        internal readonly ushort Output,Input;
        internal AuthoringWire(uint id,uint from,ushort output,uint to,ushort input)
        {Id=id;From=from;To=to;Output=output;Input=input;}
        internal string Key {get{return PrimitiveWire(From,Output,To,Input);}}
        internal static AuthoringWire Decode(object value)
        {
            var row=M(value,5);
            return new AuthoringWire(U(row,"id",1),U(row,"from",1),(ushort)U(row,"out",0,UInt16.MaxValue),
                U(row,"to",1),(ushort)U(row,"in",0,UInt16.MaxValue));
        }
        internal bool Matches(AuthoringWire other)
        {return other!=null&&other.Id==Id&&other.From==From&&other.Output==Output&&other.To==To&&other.Input==Input;}
    }

    internal static string PrimitiveWire(uint a,ushort outPort,uint b,ushort inPort)
    {
        return "p"+N(a)+"."+N(outPort)+">p"+N(b)+"."+N(inPort);
    }

    private static string StablePart(Identity id)
    {
        return (id.Instance?"i":"p")+N(id.Id);
    }

    private List<string> RootWires()
    {
        if(Scope!=0)throw Invalid("authoring must be verified from the actual root");
        return Layout.Source.Wires.Select(w=>StablePart(Find(w.From))+"."+N(w.Output)+">"+
            StablePart(Find(w.To))+"."+N(w.Input)).OrderBy(s=>s,StringComparer.Ordinal).ToList();
    }

    private static void SameNode(CanvasNode a,CanvasNode b)
    {
        if(a==null||b==null||a.Name!=b.Name||a.Kind!=b.Kind||a.Unit!=b.Unit||a.Args!=b.Args||
            a.X!=b.X||a.Y!=b.Y||a.Inputs!=b.Inputs||a.Outputs!=b.Outputs)
            throw Invalid("a retained authored primitive or instance changed");
    }

    private CanvasNode StableNode(bool instance,uint stable)
    {
        var key=ids.Values.SingleOrDefault(value=>value.Instance==instance&&value.Id==stable);
        return key==null?null:Layout.Source.Nodes.Single(n=>n.Id==key.Handle);
    }

    internal void ProveGroup(CanvasScene oldFlat,CanvasHierarchyFrame child,uint selected,string expectedGuid,
        IList<AuthoringWire> offered)
    {
        RequireSameAuthority(child,true);
        if(Scope!=0||child.Scope!=1||GuidText!=expectedGuid||instances.Count!=1||
            !KnowsInstance(1)||DefinitionFor(1)!=1||ids.Count!=oldFlat.Nodes.Count||child.ids.Count!=1||
            child.Layout.Source.Wires.Count!=0||child.StableNode(false,selected)==null||
            StableNode(false,selected)!=null||Undo||Redo||child.Undo||child.Redo)
            throw Invalid("promotion did not result in exactly the selected one-level subsystem");
        var plant=oldFlat.Nodes.SingleOrDefault(n=>n.Id==selected);
        SameNode(plant,child.StableNode(false,selected));
        var instance=StableNode(true,1);
        if(instance.X!=plant.X||instance.Y!=plant.Y||instance.Inputs!=1||instance.Outputs!=1||
            Aliases.Count!=2||child.Aliases.Count!=2||
            Aliases.Any(a=>a.Instance!=1||a.Definition!=1||a.Alias!=1||a.Slot!=0||a.Node!=selected||a.Port!=0))
            throw Invalid("promotion changed the compiled boundary shape or placed a different block");
        foreach(var n in oldFlat.Nodes)
            if(n.Id!=selected)SameNode(n,StableNode(false,n.Id));
        var crossing=oldFlat.Wires.Where(w=>(w.From==selected)!=(w.To==selected)).ToArray();
        if(offered.Count!=crossing.Length||offered.Select(w=>w.Id).Distinct().Count()!=offered.Count||
            offered.Any(x=>!crossing.Any(y=>x.Id==y.Id&&x.From==y.From&&x.To==y.To&&x.Input==y.Input&&x.Output==y.Output)))
            throw Invalid("offered cut does not account for all original wires, including fanout");
        var expected=oldFlat.Wires.Select(w=>(w.From==selected?"i1":"p"+N(w.From))+"."+N(w.Output)+">"+
            (w.To==selected?"i1":"p"+N(w.To))+"."+N(w.Input)).OrderBy(s=>s,StringComparer.Ordinal);
        if(!RootWires().SequenceEqual(expected))throw Invalid("promotion rewired an unselected endpoint or hid a crossing");
    }

    internal void ProvePlacement(CanvasHierarchyFrame after,uint instance,uint definition,uint feed,ushort feedPort,
        AuthoringWire replaced,uint inlet,uint outlet,int x,int y)
    {
        if(Scope!=0||after.Scope!=0||after.GuidText!=GuidText||after.Text==Text||
            after.Revision!=checked(Revision+1)||after.Dt!=Dt||after.End!=End||after.Solver!=Solver||
            after.instances.Count!=instances.Count+1||KnowsInstance(instance)||!after.KnowsInstance(instance)||
            after.DefinitionFor(instance)!=definition||after.ids.Count!=ids.Count+1||
            instances.Any(entry=>!after.KnowsInstance(entry.Key)||after.DefinitionFor(entry.Key)!=entry.Value)||
            after.Undo||after.Redo)
            throw Invalid("placement did not add one own instance or altered the existing definition map");
        foreach(var id in ids.Values)SameNode(StableNode(id.Instance,id.Id),after.StableNode(id.Instance,id.Id));
        var block=after.StableNode(true,instance);
        if(block==null||block.X!=x||block.Y!=y||block.Inputs!=1||block.Outputs!=1)
            throw Invalid("placement layout differs from the shown action");
        var aliases=after.Aliases.Where(a=>a.Instance==instance).ToList();
        if(aliases.Count!=2||!aliases.Any(a=>!a.Output&&a.Alias==inlet&&a.Slot==0)||
            !aliases.Any(a=>a.Output&&a.Alias==outlet&&a.Slot==0))
            throw Invalid("new instance does not own the selected typed aliases");
        var expected=RootWires();
        if(!expected.Remove(replaced.Key))throw Invalid("shown root-to-root replacement did not exist");
        expected.Add("p"+N(feed)+"."+N(feedPort)+">i"+N(instance)+".0");
        expected.Add("i"+N(instance)+".0>p"+N(replaced.To)+"."+N(replaced.Input));
        expected.Sort(StringComparer.Ordinal);
        if(!after.RootWires().SequenceEqual(expected))
            throw Invalid("placement did not replace exactly the selected root driver and add exactly the shown feed");
    }

    internal void RequireKnownTopology(CanvasHierarchyFrame actual)
    {
        RequireSameAuthority(actual,false);
        if(actual.Scope!=0||actual.Text!=Text||actual.Digest!=Digest||actual.Undo||actual.Redo)
            throw Invalid("topology restore did not reproduce the exact accepted raw snapshot");
    }

    private static int Snap(int value,int spacing)
    {
        if(spacing<1||spacing>CanvasScene.CoordinateLimit||Math.Abs((long)value)>CanvasScene.CoordinateLimit)
            throw Invalid("coordinate or grid outside supported bounds");
        long v=(long)value+spacing/2, quotient=v/spacing;
        if(v<0&&v%spacing!=0)quotient--;
        return checked((int)(quotient*spacing));
    }

    internal static string N(uint value) {return value.ToString(CultureInfo.InvariantCulture);}
    private static InvalidDataException Invalid(string why) {return new InvalidDataException("Invalid hierarchy frame: "+why+".");}
    private static object Field(IDictionary<string,object> map,string k)
    {object result;if(!map.TryGetValue(k,out result))throw Invalid("missing "+k);return result;}
    private static IDictionary<string,object> M(object o,int count)
    {var m=o as IDictionary<string,object>;if(m==null||m.Count!=count)throw Invalid("map field count");return m;}
    private static IList Many(IDictionary<string,object> m,string k,int limit)
    {var values=Field(m,k) as IList;if(values==null||values.Count>limit)throw Invalid("bounded list "+k);return values;}
    private static long I(object value,long min,long max)
    {
        if(!(value is int)&&!(value is long))throw Invalid("expected integer");
        long n=value is int?(long)(int)value:(long)value;if(n<min||n>max)throw Invalid("integer outside schema bounds");return n;
    }
    private static uint U(IDictionary<string,object> m,string k,uint min,uint max=UInt32.MaxValue)
    {return (uint)I(Field(m,k),min,max);}
    private static string S(IDictionary<string,object> m,string k,int max,bool allowEmpty=false)
    {
        string value=Field(m,k) as string;
        if(value==null||!allowEmpty&&value.Length==0||value.Length>max||value.IndexOf('\0')>=0)
            throw Invalid("invalid string "+k);
        return value;
    }
    private static bool B(IDictionary<string,object> m,string k)
    {object value=Field(m,k);if(!(value is bool))throw Invalid("expected " + k + " flag");return (bool)value;}
}
