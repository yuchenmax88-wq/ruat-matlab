RUAT Windows x64 portable workbench
===================================

Extract the entire ZIP to a new local folder, then run RUAT.Workbench.exe.
Keep ruat.exe beside it. This unsigned ZIP is not an installer. An existing
Windows x64 and .NET Framework 4.8+ WinForms runtime are required. RUAT itself
does not need a network, account, CLI toolchain, or service to run.

Desktop project workflow
------------------------
1. Open a supported .ruaw, native .graph, or .ruat model, or start with a
   bundled Model Library example. Tabs keep their own drafts and results.
2. Edit in the native source window. Check Draft (F7) validates the draft.
   F8 goes to a reported source location when one is available. Gain properties
   can validate a single literal factor edit on an eligible signal graph.
   Ctrl+Z / Ctrl+Y undo/redo the most recent native edit in that tab.
3. Save As to a new .ruaw path. Existing inputs and outputs are not overwritten.
   Reopen the new copy and run it. For separate CLI verification:
   ruat.exe workbench run COPY.ruaw NEW_OUTPUT_FOLDER
   An unchecked result is not a passing independent reference.
4. Use Workspace (F6) to inspect saved variables. Supported workspace cells
   can be edited in a draft. Scalar preview accepts one bounded native ASCII
   expression on an eligible saved graph with an attached workspace; it shows
   one finite real value without saving ans, changing history, or running a shell.
5. Source recovery keeps supported draft text separately from the original.
   Unpublished matrix work is not autosaved. Layout and appearance are saved
   locally; they do not travel with the ZIP. Use Appearance (Ctrl+Shift+T) to
   change English/Simplified Chinese shell text and light/dark areas.

Standalone RUAT scripts
-----------------------
Open a plain local .m file (strict UTF-8, up to 128 KiB) in its own tab.
This is RUAT's numerical subset, not the MATLAB runtime. Explicit Run
calculates that tab's current text in a fresh private workspace; opening,
restoring or saving a script never runs it. Save As writes a new .m name.
Failed, cancelled or obsolete results never update the next tab. Desktop
script output is bounded; larger supported scripts may use ruat calc.

Science imports and plots
-------------------------
Import supported CSV, explicitly mapped delimited TXT, or a restricted XLSX
range without running Excel or its formulas. Analyze original observations
with bounded line fitting and smoothing. Local .rusp optical-fibre archives
reopen frozen measurements without rereading the original path. PNG/SVG
export is available for supported views, including a single captured row
with its smooth points and dual-Y for ordinary linear CSV. Other modes may
be preview only. Optional monitoring is off by default and runs briefly only
for the active ordinary local CSV; it does not use a background file watcher
or read archived sources. The tested optical-fibre grid renders 3D at 8,192
cells and falls back to 2D at 8,704 cells; this is not a general size or speed
guarantee.

Native Canvas and Scope
-----------------------
Open a clean supported signal graph and select Edit Canvas, or start with
New Canvas. Move blocks, connect ports, edit supported parameters and
duplicate selected blocks. A saved .ruaw retains the supported layout and
connections. Use Scope for actual computed signal values and plots. The
same run supports pause, continue, single-step and completed-trace export.

Typed subsystems are one level deep. Group supports one eligible primitive
with one inlet and one outlet; review every crossing wire before confirming.
Place another instance by explicitly choosing a typed source and the exact
existing root wire to replace. Each instance has its own runtime state.
The current worker can undo and redo its latest verified placement while
the exact layout still matches. Group does not migrate an existing stored
v1 Canvas; Undo does not cross from hierarchy back to a flat draft.

This ZIP contains the Workbench and the matching RUAT 0.9.0 CLI. The
Workbench does not provide a physical wiring canvas or general MATLAB /
Simulink project support. The CLI includes the bounded native electrical
analysis and MAT Level 4, uncompressed real MAT Level 5, and narrow MDL
exchange commands. Optional R2024b FIG, SLX, and MLX tools are built and
distributed separately. The offline workspace HTML is not inside this ZIP.

Local state is stored separately from the unpacked folder:
- Source recovery: %LOCALAPPDATA%\RUAT\Workbench\Drafts\v1
- Dock layout:    %LOCALAPPDATA%\RUAT\Workbench\Layout\layout.v1
- Appearance:     %LOCALAPPDATA%\RUAT\Workbench\Appearance\appearance.v1
Do not delete these directories unless you intend to remove the associated
preferences or drafts. An unsigned-file warning is not a request to disable
Windows protections. Use the expected verified artifact and SHA256SUMS.txt.

中文速览：解压到新目录，运行 RUAT.Workbench.exe 并保留同目录的 ruat.exe。
在桌面编辑、F7 检查、另存为新的 .ruaw，重开后运行；F6 查看工作区。
不覆盖原工程，未做独立参考核验的结果不算验证通过。
