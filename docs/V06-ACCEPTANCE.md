# RUAT V0.6.0 · 验收与支持范围

2026-12-15，在一台 Windows x64（10.0.26300）机器上使用 Rust/Cargo 1.100.1、PowerShell 7.7.0 和 Node.js 24.22.0 完成本地验收。基于公开 V0.5.0 提交 `2400ec57306c6e36d0a31f3c67d1dc28ca15dda3`，保留原有工作台、CLI、独立 RUAT `.m` 和单文件离线 HTML。**本次本地验收时，V0.6.0 的远端 CI 尚待对同一提交核验。** [CI 49329439663](https://github.com/yuchenmax88-wq/rust-matlab/actions/runs/49329439663) 属于 V0.4.6，不是本版本的证据。

## 工件

| 文件 | 字节 | SHA-256 |
|---|---:|---|
| `RUAT-0.6.0-Windows-x64.zip` | 2,690,501 | `445D10B7A0E09A7420D8F84F090CE0CE1E8EB08E4E1E6EFC9D82A67D5D61FAC4` |
| `RUAT-0.6.0.html`（独立离线工作区） | 391,770 | `FFC26FBDA4D02A2427C444D2B0977A3606640954E875FA2464AE3413B069594C` |
| ZIP 内 `RUAT.Workbench.exe` | 1,479,680 | `92E8F30ECBF737DBC0F9CF77E5295E8A865B7DA2243C3F06D9CA0D6679C0675A` |
| ZIP 内 `ruat.exe` | 1,204,736 | `4A828EDBF12D77FC05B2D81D44FB131DCB095D9C9EA72C645E49A5547445DB33` |

Windows ZIP 仅含这两个 EXE、`LICENSE.txt`、`README.txt`、`SHA256SUMS.txt`。完整解压到新目录，两个 EXE 同目录。依赖 Windows x64 和 .NET Framework 4.8+，不要求网络或 MATLAB；ZIP 未签名，也不是安装器。同一构建的两次打包逐字节一致，不代表不同机器重编的二进制也一致。单文件 HTML 不放在 ZIP 内。

## 验收范围

| 项目 | 实际验证 | 范围 |
|---|---|---|
| 原有工作台 | 同包的 12 套桌面回归；两 `.m` 标签和独立重开 30＋2 项；工程编辑、另存与跨进程重开 35＋17 项，CLI 逐点对照。 | `.m` 是 RUAT 原生数值子集，只有明确执行才运行。旧工程结果的 `unchecked`（退出码 3）保留原含义。 |
| 数据导入 | 普通 CSV、显式映射 TXT、受限 XLSX。Excel 1900/1904 两套日期系统对照 276 个图桶；不运行 Excel 或公式，拒绝假日期和不支持的选择。真实中文列名、缺测、原始行列、单位与时间基准保留。 | 工作台普通数据输入上限 16 MiB，原值分析最多 4,096 个选定源点，不能拿图桶或缺测估值代替原样。旧 CLI 与绘图投影的适用范围不同。 |
| 二维与三维显示 | 十类二维和五类光纤三维显示均在正式解包件通过。明确验证原始图例、单位、选中点、缺测与阈值状态；源和归档未被改写。 | 对数 Y、极坐标和多子图只预览；新增三维曲线、散点、网格和等值线只预览。普通单线、受支持的叠图、散点与光纤二维/曲面的导出各有独立范围。 |
| PNG / SVG | 独立解析 PNG 像素和矢量 SVG，核对单位、轴、原始值、缺口和来源。普通线性 CSV 双 Y 轴导出保留独立量程、单位与断线；单个归档物理行可保存原值＋平滑的同图报告，两处独立核实的派生中心不连线。 | 已有文件不覆盖，取消或过期请求不发布。映射 TXT/XLSX 的派生分析与三维派生层不在报告导出范围。 |
| 冻结归档与容量 | `.rusp` 在原 CSV 移走后可复算。8,192 格正样本绘成 15,330 个三角面；只在测试副本去掉填充后的图对照，投影区域内变动 10,407 像素、外部 0。8,704 格明确拒绝三维，同源 512 个实点保留到二维和 PNG/SVG。 | 两个测试网格的正确性证据，不是通用三维容量、刷新速度或 50 ms 保证。 |
| 手动刷新与限时监看 | 持锁、短截、坏尾和变更结构均保留旧图；同名完整新文件可提交。实际 Rust 已返回的过期结果在停止或切页后仍被拒绝；移走原 CSV 的归档回放零次打开普通源。一次实际计时器在约 2.04 s 首次读取，停止后又等一个间隔，未再打开源。 | 只对当前活动的普通本机 CSV 显式开启，默认关闭。约 2 s 间隔，最多 15 s 或 6 次，连续失败 2 次停止；离开/关闭也停止，不自动恢复，不监看映射 TXT、XLSX 或 `.rusp`。 |

归档容量和刷新时序使用同一生产源与正式 CLI 的隔离原生测试探针验证；探针、负对照、夹具输出和日志不在 ZIP 内。独立离线 HTML 由 Node 执行实际嵌入的 WASM；这个测试不是对所有浏览器界面操作的认证。本轮未运行已有的一千万行压力测试，未测 OS 冷缓存、跨机器性能或相对 MATLAB 的速度，不包含 V0.7 图形画布、拓扑多物理模拟或 MATLAB 文件交换模块。

## 复验

先从仓库根运行 `cargo run --locked --offline --example quality -- --full`。本轮 193 项通过、0 项失败、1 项既有压力测试未运行，另有七组工程共 49 项独立数值对照。离线页在 `target/RUAT.html`；单独复验用 `cargo run --locked --offline --example offline` 后执行 `node validation/offline.mjs`。

以下命令面向已经取得 ZIP 的用户。固定同一对 EXE，用新的本地临时目录，不覆盖旧结果。

```powershell
$zip = (Resolve-Path -LiteralPath './RUAT-0.6.0-Windows-x64.zip').Path
$run = Join-Path $env:TEMP ('ruat-v06-' + [Guid]::NewGuid().ToString('N').Substring(0,8))
[void][IO.Directory]::CreateDirectory($run)
$app = Join-Path $run 'app'
pwsh -NoProfile -File desktop/verify-portable.ps1 -PackagePath $zip -ExtractDirectory $app -RunNativeTests
$appHash = (Get-FileHash -LiteralPath (Join-Path $app 'RUAT.Workbench.exe')).Hash
$cliHash = (Get-FileHash -LiteralPath (Join-Path $app 'ruat.exe')).Hash
pwsh -NoProfile -File desktop/test-script.ps1 -AppDirectory $app -AppSha256 $appHash -CliSha256 $cliHash
pwsh -NoProfile -File desktop/test-workbench-v05-loop.ps1 -AppDirectory $app -AppSha256 $appHash -CliSha256 $cliHash
pwsh -NoProfile -File desktop/test-science-acceptance.ps1 -AppDirectory $app -RunDirectory (Join-Path $run 'a')
pwsh -NoProfile -File desktop/test-science-3d-acceptance.ps1 -AppDirectory $app -RunDirectory (Join-Path $run 'b')
```

二维验收应为 10/10，三维应为 5/5；三维脚本使用发布源码里的 194 字节 LF `projects/minimal.graph`。早期预览夹具仅在最后一行额外含一个 CR，不使用它代替发布夹具；独立网格夹具 `tests/v06_legacy_native_wide.csv` 有意保留 UTF‑8 BOM 和 71 个 CRLF。要检查跨进程原生画面和 CLI 一致性，不只核对 JSON 退出码。

本地验收收据 SHA-256：完整功能 `9411985B4AF430592E64C3759F776A500BF44C1C8150D180A18194EAEAA0D809`；二维 `4131A1E6AEDB89B0442B8096EB3179BC50B21F821E96D522810909DAC9648640`；三维 `4CE12B782194D3561001727F6CA58791747F971193FC65E3085DE960A7098AB2`；独立探针 `BD0825547B2792181D58EB2FBC66297746A0C50F1A1FA653BC51946327402EB6`。
