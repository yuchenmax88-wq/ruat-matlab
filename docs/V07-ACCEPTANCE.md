# RUAT V0.7.0：本地验收与支持范围

V0.7.0 新增 Windows 原生信号画布、同会话示波和有限的一级类型化子系统。既有工程、RUAT 脚本、数据分析和独立离线工作区继续保留。以下结果来自 Windows x64 同一正式候选和全新解包复跑；独立诊断程序另行标示。本次本地验收时，V0.7.0 的远端 CI 尚待对同一提交核验。

## 文件与校验

| 文件 | 字节 | SHA-256 |
| --- | ---: | --- |
| RUAT-0.7.0-Windows-x64.zip | 3,411,226 | 3DB0DCFB86B3E901A2CE13B8DF02549F5B64CFDBCDF56DA7B190EBA834F5C123 |
| ZIP 内 RUAT.Workbench.exe | 1,828,864 | 712D04A730BD71600A9B86A0577F161447094A845F30DE394832E92B32DF08E0 |
| ZIP 内 ruat.exe | 1,575,424 | 61E309FF23FD531B84ADD51EA14B0C6A854543FE5665D63BA8DDE616135F4DCA |
| 独立 RUAT-0.7.0.html | 391,770 | 6C191D4E595620F9F5F2A89B2BBB92A778A95E2A81F7468AD7BDA13780B56A93 |

完整解压到新的本机目录，保留同目录的两个程序。便携 ZIP 严格只有两个程序、LICENSE.txt、README.txt、SHA256SUMS.txt，不含安装器、.NET Runtime、诊断程序或用户数据。需要 Windows x64 和 .NET Framework 4.8+。同一次构建打包两次字节相同；校验值不是数字签名，也不证明独立编译得到相同字节。独立 HTML 不在 ZIP 中，不包含 Windows Canvas。

## 实际验收

| 范围 | 本地证据 |
| --- | --- |
| Rust 和轻量入口 | 273 项通过、0 失败、2 项标记忽略。千万行压力用例未跑；另一项是子进程入口，由父测试实际运行两次。严格格式和全目标 Clippy、7 组工程/49 项独立量核对、Release、独立文件中实际嵌入的 WASM 与 Node 验收通过。未把 Node 等同于另一次实浏览器验收。 |
| V0.5 工作台 | 同解包两程序复跑 12 套原生回归、两份独立脚本的编辑/另存/重开/CLI、同一工程编辑、另存新档、重开后独立复算。 |
| V0.6 科学数据 | 同包二维 10/10、光纤三维 5/5；受限 XLSX、显式映射文本、原始选定行列、CSV 手动刷新和短时显式监看、PNG/SVG 和同一原值＋平滑图形。冻结 .rusp 在源文件移走后重新打开。处理用原始实测和缺测，不把显示估值当实测。 |
| 大档科学视图 | 8,192 个原格，真实默认的二维绘图区和 15,330 个三角面；独立无填充对照的成对图在投影面内有 10,407 个因果像素差，面外 0。8,704 个原格在新进程明确拒绝 3D，二维保留 512 个点并用 PNG/SVG 各自核对原值。这些是固定合成档位的结果，不保证所有数据形状、刷新速率、绘图帧率或跨机器性能。 |
| 原生平面画布 | 从空白画布建立阶跃、误差求和、PID、被控对象和示波器，真的连反馈线、移动块并另存。仅搬动该新工程后不同进程重开，连接、参数、布局及 15,001 个采样点与严格 CLI 和解析核对。多选复制保留区内连线，区外不补线；显式重新接线后才有合法可执行副本。 |
| 同会话示波 | 真实运行未完成时已绘制提交点；单步、暂停不前进、继续、停止、封存后原结果分页和导出。无据或过期回包不影响其他页。PID 的 15,001 点和混合 BDF2 31 个边界／8 个事件与严格参照核对。实际信号值显示在示波页，未在每根线上加实时标签。 |
| 一级子系统与独立重开 | 同一原生窗口实际审阅 Plant 跨界线并分组；取消不改变旧稿或旧曲线。明确选信号源和旧接收边再放置第二实例，各自保有状态。最近一次放置在同工作进程可精确撤销/重做，另存不会覆盖旧文件。只搬新 .ruaw 后独立重开，两个电压通道及时间各 15,001 行与独立严格图模型／归档 CLI 的 binary64 值一致。PID 与解析的最大电压差为 4.44×10⁻¹⁶ V。 |
| 分层验收 | 工程、平面画布和示波的主要回归用未修改的解包程序；子系统详细控件、真实延迟回包、跨进程和两档容量使用相同冻结源码另编的外置检查程序及同包 ruat.exe，既不装包也不替代正式程序。另用未修改的正式程序公开打开已移动的两份类型化工程，并观察到实际类型化子进程以及干净退出。 |

源指纹 SHA-256：847B3508A25C0795E9B2CD12067B6C081CFBC3575835B56B02FD684C6441A0EC，共 215 个明确列出的文件。完整质量记录 SHA-256：1F00650F582BE0741669AD45FE7C5B3649E9E09FE426F8492C7A42CB8BC15362。完整原生同包记录和独立专项记录按实际测试分开归档；不把此前预览的计数合入本次。

## 操作与限制

开可执行的原生信号图，选「编辑画布」，或用「新建画布」。在画布拖动、连线或修改受支持的块参数。连接错误需要实际修复；独立 .canvas 草稿可保存未完成布局，不等同于可运行工程。确认后用新路径另存 .ruaw。工程的原件、已有目标和不支持的附带画布不会被暗改。

子系统限一级：可将一个符合条件的原语块按一个类型化输入和一个输出分组，须查看全部跨界线。放置另一实例必须明确选现有信号源和要替换的根图旧边。撤销/重做适用于同次工作进程的最近一次放置，且必须仍匹配已确认的前后状态。未做嵌套、任意块组、子系统内事件编辑、每实例参数覆盖、已存旧 v1 的自动转换或跨格式撤销。不能用旧程序的平面模型运行证明它支持编辑新子系统。

科学绘图各预览图与可导出图的范围见 [V0.6 验收](V06-ACCEPTANCE.md)。监看默认关闭，仅对活动的普通本机 CSV 显式开启短时检查，不自动回读归档路径。原生 .m 是 RUAT 数值子集，不启动 MATLAB。没有浏览器 Canvas、拓扑物理网络、MATLAB/Simulink 文件适配、OS 冷启动或跨机性能结论。

## 从确切源码复验

在可信发布源码根目录、干净独立临时输出中执行：

```sh
cargo run --locked --offline --example quality -- --full
```

打包与旧有验收见[便携说明](PORTABLE-WINDOWS.md)。将原生脚本、科学绘图和 Canvas 测试指向同一组刚解包的程序。新目录须不存在，且 Canvas 测试目录使用短的本机临时根。

```powershell
$app = Join-Path $env:TEMP 'r07-extracted'
$appSha = (Get-FileHash -LiteralPath (Join-Path $app 'RUAT.Workbench.exe')).Hash
$cliSha = (Get-FileHash -LiteralPath (Join-Path $app 'ruat.exe')).Hash
./desktop/test-science-acceptance.ps1 -AppDirectory $app -RunDirectory (Join-Path $env:TEMP 'r07-a')
./desktop/test-science-3d-acceptance.ps1 -AppDirectory $app -RunDirectory (Join-Path $env:TEMP 'r07-b')
$params = @{ AppDirectory=$app; ExpectedWorkbenchSha256=$appSha; ExpectedCliSha256=$cliSha }
./desktop/test-native-canvas.ps1 @params -RunDirectory (Join-Path $env:TEMP 'r07-k1')
./desktop/test-native-canvas-live.ps1 @params -RunDirectory (Join-Path $env:TEMP 'r07-k2')
./desktop/test-native-canvas-duplicate.ps1 @params -RunDirectory (Join-Path $env:TEMP 'r07-k3')
```

另存项目可用同包 CLI 的 workbench run 独立复算。无独立参考的结果正常为 unchecked（退出码 3），不能把它当作“通过参考验证”。实时运行、检查已支持的错误和通过独立数值参考是三个不同层次。

