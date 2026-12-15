# Native Canvas: flat signal graphs

This Windows Workbench slice edits flat signal graphs in the same application. **New Canvas** opens an empty editor. Use the block fields to add and configure nodes; drag known output to input ports to connect them. Drag a placed block to move it. Use the Canvas undo and redo commands for accepted edits. A red missing-input marker still identifies a real input; an unknown or out-of-range port cannot be wired by dragging.

**Edit Canvas** opens a clean, idle saved signal graph. The saved source mirror is read-only while Canvas is open. If an existing project has an unsupported, invalid or mismatched Canvas attachment, the editor refuses it rather than synthesizing a replacement. An otherwise valid frozen project can still run in the ordinary project tab. Scripts, equations and science archives do not enter Canvas.

**Save Draft As** writes a new standalone UTF-8 `.canvas` file and can retain an incomplete graph. Reopening the file does not compute it. It is not a private automatic recovery file and does not update an existing project. **Save Canvas Project As** writes a new compiled `.ruaw` and reopens it. If a change invalidates the old comparison reference, the new copy may detach the reference only with explicit confirmation. Neither save overwrites the original. After publication, the ordinary **Run** button computes the frozen graph and shows the usual waveforms. It cannot run an unpublished draft.

Limits: two active Canvas worker slots; 384 KiB per graph document, 512 nodes, 4,096 wires; Canvas editing of engineering projects is capped at a 16 MiB frozen project envelope. Ordinary project opening retains its existing limits. This flat-graph slice does not add grouping or a standalone Canvas browser bundle. The older offline worksheet remains separate.

## Live Scope

Use **Live Scope** on an active Canvas with a valid flat graph and 1–12 actual Scope channels. **Start** creates one new paused Rust session with no committed samples. **Step** exposes exactly one accepted boundary. **Continue** drives that session, and **Pause** takes effect after the current numerical boundary; it does not rewind or run again. Selecting another result pane keeps the active document running. Changing document pauses the old run and invalidates its pending view reads and exports. **Stop** clears Scope output without editing the graph. A confirmed graph edit or project publication invalidates the old trace.

The live view shows up to 128 recent committed points. Finishing seals the same result, which can be reviewed in pages of at most 512 samples and exported as CSV to a new file. CSV time is in simulation seconds; it uses original Rust decimal representations, not values reconstructed from pixels. Incomplete graphs and unfinished or failed traces cannot be exported as complete results. The separate ordinary **Run** workflow still computes a saved engineering project.

To test the real Live Scope entry point in the same normal Workbench build, pass both binary hashes:

```powershell
pwsh -NoProfile -File desktop/test-native-canvas-live.ps1 -AppDirectory <matching-build> -RunDirectory <new-short-temp-child> -ExpectedWorkbenchSha256 <SHA256> -ExpectedCliSha256 <SHA256>
```

The runner builds a PID graph from a new Canvas, compares its 15,001 committed values to the strict CLI graph and a closed form, and compares a 31-boundary mixed-rate BDF2 graph with eight events. It also checks actual plotted pixels, pause, stop, paging, and stale-export refusal. A source candidate is not evidence that these checks have passed.

## Duplicate selected blocks

Ctrl-click block bodies to toggle a same-document selection, then choose **Duplicate selected**. A copy creates fresh identities and copies wires only when both endpoints are selected. It lists the omitted incoming and outgoing connections; no crossing wire is silently reattached or given a default input. The offset is +48/+48 Canvas units. Position, parameters and declared ports are checked against the returned graph before the copied blocks become selected. One undo removes the whole operation; it does not roll back the other tab or reuse committed identities.

Stop or pause a running Scope before editing. A successful copy invalidates that tab's prior trace. A copy rejected before publication does not replace the accepted draft. A focus change prevents an older request from remapping a later selection. Reconnect cut inputs explicitly before saving a new compiled project. The incomplete copy can instead be explicitly saved as a standalone draft.

The synthetic native duplicate gate uses the same Workbench and CLI hashes:

```powershell
pwsh -NoProfile -File desktop/test-native-canvas-duplicate.ps1 -AppDirectory <matching-build> -RunDirectory <new-short-temp-child> -ExpectedWorkbenchSha256 <SHA256> -ExpectedCliSha256 <SHA256>
```

It checks actual Ctrl selection and copy, boundary cuts, undo/redo, stale tab handling, reconnects, an independently reopened new project, and 15,001 samples. The copied and original controller outputs must agree without changing the original PID output. This does not add clipboard exchange, group movement or subsystem modeling.

## Targeted verification

Build the Workbench and matching Rust CLI from this same source. Run the native gate under PowerShell 7.2+ with a **new short child directory** of the local OS temp directory; its optional hashes pin both executables. The gate starts the real Workbench in two successive processes, constructs a feedback PID graph from empty, verifies invalid-draft behavior and compares the moved `.ruaw` on the full 15,001-sample waveform against the independent graph CLI and a closed form.

```powershell
pwsh -NoProfile -File desktop/test-native-canvas.ps1 -AppDirectory <matching-build> -RunDirectory <new-short-temp-child>
```

The focused Rust tests are `v07_graph_document`, `v07_canvas_project`, `v07_canvas_cli`, `v07_canvas_source`, `v07_canvas_draft`, and `v07_live_canvas_worker`. The native transport is a bounded local pipe, not a server or a browser dependency.
