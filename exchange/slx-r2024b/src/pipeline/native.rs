use super::CheckedChain;
use ruat::{
    engineering_project::{Asset, CanvasCheck, EngineeringProject, SourceAssets},
    graph_document::{Edit, Editor, GraphDocument, NodeId, PortId, Position},
};

fn issue(e: impl std::fmt::Display) -> String {
    format!("P_SLX_NATIVE {e}")
}

pub(super) fn encode(p: &CheckedChain) -> Result<String, String> {
    let model = format!(
        concat!(
            "ruat-graph 1\ntime 1 3\nsolver discrete\n",
            "block C constant 1 {}\nblock G gain 1 {}\nblock Out1 log 1\n",
            "wire C G\nwire G Out1\n"
        ),
        p.scalar.constant, p.scalar.gain
    );
    let doc = GraphDocument::import_graph(&model).map_err(issue)?;
    let names = doc
        .nodes()
        .map(|n| (n.id, n.name.as_str(), n.kind.as_str()))
        .collect::<Vec<_>>();
    if names
        != [
            (NodeId(1), "C", "constant"),
            (NodeId(2), "G", "gain"),
            (NodeId(3), "Out1", "log"),
        ]
    {
        return Err(issue("native roles changed"));
    }
    let edges = doc
        .connections()
        .map(|c| (c.from, c.to))
        .collect::<Vec<_>>();
    if edges
        != [
            (PortId::output(NodeId(1), 0), PortId::input(NodeId(2), 0)),
            (PortId::output(NodeId(2), 0), PortId::input(NodeId(3), 0)),
        ]
    {
        return Err(issue("native wiring changed"));
    }
    let mut editor = Editor::new(doc);
    for (i, [x, y, _, _]) in p.scalar.rectangles.into_iter().enumerate() {
        editor
            .apply(Edit::MoveNode {
                id: NodeId(i as u32 + 1),
                position: Position { x, y },
            })
            .map_err(issue)?;
    }
    let doc = editor.into_document();
    let mut source = doc.export_graph().map_err(issue)?;
    if !source.ends_with('\n') {
        source.push('\n');
    }
    source.push_str("# ruat-slx-source-port Out1 sid=3 kind=Outport port=1 native=log\n");
    let mut assets = SourceAssets::new(source).map_err(issue)?;
    assets.insert(Asset::Canvas, doc.encode()).map_err(issue)?;
    let project = EngineeringProject::compile(assets).map_err(issue)?;
    if project.canvas_check() != CanvasCheck::Matched {
        return Err(issue("Model and Canvas differ"));
    }
    Ok(project.encode())
}
