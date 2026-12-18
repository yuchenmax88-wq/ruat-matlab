# RUAT 当前进度与交接记录

## V0.9.0 · 有界文件交换

本版新增有限范围的数据和项目交换，不是 MATLAB/Simulink 全量兼容。Windows 工作台通过画布搬移复算，RLC 对照核验波形和物理审计；详见 [V0.9 验收](V09-ACCEPTANCE.md)，以及[正式便携构建](V09-WINDOWS-REPRODUCIBLE-BUILD.md)。

## V0.8.0 · 拓扑电路 CLI

从节点、元件和有向端子生成方程，不需要为每张电路手写模型方程。该版保留旧信号图/画布与旧方程模型的工作流，新增按分析方式限定的 `ruat physics` 输入、诊断、波形和物理审计。支持范围、3,001 个共同时间点的 RLC 对照、稀疏矩阵规模与公开复算步骤见 [V0.8 验收](V08-ACCEPTANCE.md)。

版本门禁使用不计时的 `quality --full --no-bench`。此处不记录同版本的 Windows 便携包、远端 CI 结果或 MATLAB 比较；下文旧版证据不转作本版本验收。

## V0.7 历史交接

**RUAT 0.7.0 · Windows x64 本地验收通过。** 原生画布、同会话示波和有界一级子系统已按实际编辑、另存、移动重开和独立全波形核验。已复测 V0.5 多标签工作台和原生脚本、V0.6 绘图与原值/归档。本次本地验收时，V0.7.0 的远端 CI 尚待对同一提交核验。

| 项目 | 当前交接状态 |
| --- | --- |
| 本地正式候选 | [V0.7 验收、校验值及命令](V07-ACCEPTANCE.md)；同一正式 Windows ZIP 解包验证，独立离线 HTML 分开保留。 |
| 子系统范围 | 一级、合格单块、单入单出。显式选线放置第二实例，同进程最近一次放置可受限撤销/重做。不能自动转换旧已存画布。 |
| 下一步 | 依[路线图](ROADMAP.md)单独验收 V0.8 的拓扑建模，不把既有 RLC 方程、预览或本地数值对照当作正式物理网络。 |

## 2026-12-15 · Windows V0.7.0 本地正式验收

从同源码运行 cargo quality 全量入口、旧离线工作区和同包原生回归；另用同冻结源码外置诊断验证移动工程、真实迟返和容量对照。验证范围、复现命令与校验值均在 [V0.7 验收](V07-ACCEPTANCE.md)。远端 CI 另行查证。

## V0.6 历史快照

**RUAT 0.6.0 · Windows x64 本地验收通过。** 这一版新增离线科学绘图、原始数据分析、冻结归档和有界导出；保留 V0.5 工程与 RUAT 脚本。具体验收、复现命令和未测项见 [V0.6 验收](V06-ACCEPTANCE.md)。本次本地验收时，V0.6.0 的远端 CI 尚待对同一提交核验。

[换设备步骤](CONTINUE.md) · [完整路线图](ROADMAP.md) · [工程文件与数据库](PROJECT.md) · [验收记录](VALIDATION.md) · [协作约定](../AGENTS.md)

## 当前快照

| 项目 | 交接状态 |
|---|---|
| 工作台 | 同一便携包可复算原有工程，保留多标签、诊断、矩阵单格编辑、信号图边界级单步和独立 RUAT `.m` 工作流。新加入有界二维/三维科学视图、显式原值拟合与平滑。 |
| 归档与导出 | 选定光纤数据可冻结到 `.rusp` 后离线重开；按视图支持 PNG/SVG。同图原值＋平滑仅限单个归档物理行；双 Y 轴报告仅限合格的普通线性 CSV。 |
| 证据 | [V0.6 验收](V06-ACCEPTANCE.md)记录同包输入、输出与试验边界；[V0.5 历史验收](V05-ACCEPTANCE.md)仅供该版本参考。 |
| 接手动作 | 先按[接续指南](CONTINUE.md)复核本地与远端实际基线；随后独立切出 V0.7，同窗画布的编辑、校验、保存和重新打开单独验收，不能把后续预览当作 V0.6 成果。 |
| 能力边界 | 未做跨机或 OS 冷缓存验证，不证明千万点桌面交互、MATLAB 速度优势、通用 Canvas、拓扑物理模拟或 MATLAB 文件交换。 |

## 2026-12-15 · Windows V0.6.0 本地正式验收

- 从公开 V0.5.0 基线 `2400ec57306c6e36d0a31f3c67d1dc28ca15dda3` 裁出的 V0.6 交付范围；ZIP 与单文件离线 HTML 为独立工件，未合入更高版本预览。
- 同源执行 `cargo run --locked --offline --example quality -- --full`：193 项通过、1 项千万行压力测试未运行；七组工程 49 项独立数值检查、旧 RC/热模型及独立 HTML 的真实 WASM 通过。
- 同一份五件 ZIP 双打包逐字节一致。新解包复跑 V0.5 的 12 套原生、独立脚本和跨进程工程闭环，再通过 V0.6 的十类二维、五类三维以及原值、刷新、导出回归；测试探针未入包。
- 光纤容量对照：8,192 格在受验场景绘成 15,330 个三角面；8,704 格明确拒绝三维并保留 512 个二维点及 PNG/SVG。图形边界、同一工件的 SHA-256 和复验方式见 [V0.6 验收](V06-ACCEPTANCE.md)。
- 远端 CI 尚待对正式提交核验；旧 CI 不作为该版本证据。

## 2026-12-15 · Windows V0.5.0 交付候选验收

- 纯 V0.5 从公开的 `f1076c1` 构建，保留原有独立轻量工作区；未并入后续科学绘图、Canvas、物理网络或 MATLAB 文件模块。Windows 包为便携 ZIP，不是安装器。
- 实跑 `cargo run --locked --offline --example quality -- --full`：152 项 Rust 测试全过、49 个独立数值检查、旧 RC/热模型和真实 WASM/Node 验证通过。
- 在同一个已校验的解包目录运行 `desktop/verify-portable.ps1 -RunNativeTests`、`desktop/test-workbench-v05-loop.ps1`、`desktop/test-script.ps1`；12 套原生回归、同工程 35＋17 条和脚本 30＋2 条全部通过。正式 ZIP 上另外串行测了 8 对空白工作台进程，新路径与同路径重启分列。
- [V0.5 验收记录](V05-ACCEPTANCE.md#同一份交付候选的本地结果)保留工件哈希、环境、启动数据和边界。未做 OS 冷缓存、跨机器正式认证、安装器或完整 MATLAB 兼容。本次本地验收时，V0.5.0 的远端 CI 尚待提交后核验；旧流水仅属于 V0.4.6。
- 下一个可执行项：单独切出 V0.6 的时间序列和科学绘图最小闭环，逐项验证数据映射、缺测/异常处理和导出，不把后续预览当作本版发布件。

## 已完成里程碑

- [x] [V0.0 · e87bf10](https://github.com/yuchenmax88-wq/ruat-matlab/commit/e87bf104bf132dc1c5a2de3f0863456e4c44311a)　技术调研与自研边界。
- [x] [V0.1 · 391eb58](https://github.com/yuchenmax88-wq/ruat-matlab/commit/391eb581f1de6e45982f581ac3f1e28746bc01fe)　量纲检查、方程编译、RK4 和验证报告。
- [x] [V0.2 · 5eb08d7](https://github.com/yuchenmax88-wq/ruat-matlab/commit/5eb08d7e89873f99797a5970e461e380e1c857d3)　矩阵、QR、脚本工作区、拟合仿真联动和离线页面。
- [x] V0.3.0　设备整组版本锁定、待审数据批量导入、审核记录、独立参考值、工程与工作区快照、联合扫描和离线读写。验证数据为理想模型与合成值。
- [x] V0.3.9　基础层：复数的加减乘除、共轭转置与频响示例；七基本量纲的 `Unit` 解析/换算；`Numeric` 统一工作区与 `ruat-workspace 2` 快照；CSR 构造、转置、spmv、CG；`Waveforms`/`Signal` 重采样与积分；`verify`/`sample`、`convert` 命令；离线页面复数与稀疏示例；`--example quality` 质量门禁与 CI。详见[基础层与边界](FOUNDATION.md)。

## V0.4 执行清单

- [x] V0.4.0　最小契约。显式实标量端口、单位与类别、错误定位、旧快照、审核材料与数值通过分开。
- [x] V0.4.1　[三节点无状态图](../projects/minimal.graph)、端口校验、确定性拓扑、环路定位、状态反馈、同拍曝光和双时钟、旧工程回归与[接口说明](GRAPH.md)。
- [x] V0.4.2　[模块库](../src/graph/blocks.rs)、端口和参数描述、[正常与异常测试](../src/graph/tests.rs)。
- [x] V0.4.3　[求解器](../src/ode.rs)与[事件调度](../src/graph/runtime.rs)：Euler、RK2、RK4、RK45、后向 Euler、BDF2、离散以及有向阈值重置。
- [x] V0.4.4　[控制系统](../src/control.rs)与[数值验收](../src/graph/numerics.rs)：PID、状态空间、传递函数、开闭环、时域和频域、零极点及稳定性。
- [x] V0.4.5　[七组集成工程](ACCEPTANCE.md)，含 RC/RLC 方程与模块图对照、独立参考、失败用例和可机读报告。
- [x] V0.4.6　[单位、求解和控制边界补丁](#v046-补丁范围)通过该版本的 Windows 门禁，属于 V0.4 历史验收。

Rust 完整门禁：`cargo run --locked --offline --example quality -- --full`。下一阶段按[路线图](ROADMAP.md)推进 V0.6，优先验收数据导入、单位与来源保留、缺测处理与离线绘图。AI 入口是可选功能，不影响原生与离线路径的验收。

## V0.4.6 补丁范围

本地 V0.4.6 基于 `main` 的 `085eb95`，不以该提交号标记本轮代码。独立算例的参考、容差和通过标准不变。

1. **单位类别。** 过去主要按单位字符串后缀识别 Hz 和角速度；现在按解析后的因子识别，`Hz^1` 与 `rad*s^-1` 仍按一圈等于 2π 弧度的关系换算，不把普通 `1/s` 猜成频率。旧版设备记录和工程参数扫描将 K 与 °C/°F 归为同类温标以保留换算；图端口里的 K 仍为线性量。
2. **隐式 Newton。** 从“按数值大小加固定 1 的残差阈值”改为按状态尺度探测雅可比、平衡残差各行。除残差恰为零外，同时要求缩放残差和估算状态修正足够小；仍可能因病态、奇异或迭代不收敛报错。
3. **BDF2 历史。** 过去到离散时钟时可能无条件丢历史；现在与连续右端无关的时钟和被保持器隔离、尚未改变其输出的变化不触发重启。影响连续右端的已知不连续变化及状态重置仍重启；步长比超界时仍退回后向 Euler。
4. **有向过零。** 用方向夹逼和显式步的舍入补偿代替“进入阈值附近即触发”。仅处理接受步端点可见的过零，不能据此发现全部穿越或相切。
5. **事件试步。** RK45 的内部事件探测和截断步必须满足其嵌入误差检查；必要时拒步重试，最小步长仍不满足则报错，不提交事件或状态。BDF2 在已接受步端点之间线性定位并估计事件状态，避免探测时跨越后向 Euler 回退条件改换公式；不是高阶稠密输出。
6. **控制分析。** 稳定性改用移位 Routh 判别；接近给定边界或数值不足以判别时返回 `Boundary`。串联/负反馈遇系数乘积越界可尝试等比缩放，不能保留系数时仍报错；采样 PID 的零阶保持滤波同时保留短周期小增量和长周期可表示的衰减。Bode 精确零幅保持显式报错（不是有限 dB 点，且相位未定义）。极端病态系数下 `poles()` / `zeros()` 的求根质量仍未解决，稳定性结论不能当作精确根坐标。

**2026-12-14 · Windows 本地验收。** `cargo run --locked --offline --example quality -- --full` 退出码 0：格式和 Clippy 检查通过；110 项 Rust 测试通过；七组理想工程共 49 项独立参考检查，零失败；release CLI 显示 `RUAT 0.4.6`，本次二进制为 743936 字节；内嵌 WASM 构建及 Node 离线检查通过。另行独立抽验 20 组新边界和 30 组旧 CLI 行为、ODE API 2/2、控制 API 9/9。高阶稳定性套件有 2115 个侧别已知的难例返回 `Boundary`，记录为保守拒判，不计作自动精确分类。

不扩充文件格式、桌面工作台、MATLAB 文件交换或通用 DAE。本轮未做远端 CI、桌面安装包或实机 MATLAB 验证，不把本机 release 构建描述为已发布安装包。

## 接手时先看哪些文件

| 要解决的问题 | 现有实现和验证 |
|---|---|
| 方程如何编译、状态如何求解 | [模型](../src/model.rs)、[表达式](../src/expression.rs)、[RK4](../src/solver.rs)、[解析解测试](../tests/numerics.rs) |
| 如何共用信号形状和量纲 | [实数矩阵](../src/matrix.rs)、[工作区](../src/workspace.rs)、[单位和参数](../src/catalog.rs) |
| 如何保持旧工程可读、参数可追溯 | [工程](../src/project.rs)、[设备库](../src/database.rs)、[工作区快照](../src/workspace/snapshot.rs)、[工程测试](../tests/project.rs) |
| 如何复算和核对结果 | [CLI](../src/main.rs)、[报告](../src/report.rs)、[RC 工程](../projects/filter.ruat)、[RLC 参考点](../validation/rlc.checks) |
| 如何验证离线页面 | [WASM 桥接](../ui/bridge.rs)、[工作区](../ui/workbench.html)、[离线测试](../validation/offline.mjs) |

第一轮复用现有数值和单位约束，先确定模块图的执行语义。避免把画布、文件读取或 UI 状态放入求解器。改动格式时保留已保存的 `ruat 1`、`ruat 2` 和 `ruat-workspace 1` 样例做回归。

## 交接日志

### 2026-12-14 · V0.3 验收后建立接续入口

- 已核对 `Cargo.toml`、历史提交和开发分支。整理 `AGENTS.md`、README、路线图、进度页及换机指南。此轮只改文档。
- Windows x64，Rust 1.100.1。`cargo test --locked --offline` 通过 44 项。`cargo run --locked --offline --release -- project projects/filter.ruat` 返回 pass，501 个采样点，3 个检查通过，5 ms 时为 4.966310264990419 V。
- `node validation/offline.mjs` 对本机已构建的离线页面通过。新设备需先执行 `cargo run --offline --locked --example offline`。详细构建步骤见[接续指南](CONTINUE.md)。
- 下一步为 V0.4.1-01，尚未编写信号图代码。没有需要从旧会话恢复的凭据、临时文件或测试输入。

### 2026-12-14 · V0.3.9 基础层提交前核对

- 本轮把工作区中的 0.3.9 基础层改动（版本号、复数 `numeric.rs`、量纲 `units.rs`、CSR/CG `sparse.rs`、`signal.rs`、`validation.rs`、`analysis.rs`、`array.rs`、`limits.rs`、`workspace/snapshot.rs`、离线页面与测试）整理为一次提交并推送到 `v0.3`。
- 本机实跑（Windows x64，Rust 1.100.1，离线）：`cargo fmt --check` 通过；`cargo run --locked --offline --example quality -- --full` 通过（格式、rustfmt、Clippy `-D warnings`、64 项测试、release 构建、`project projects/filter.ruat`、`projects/heating.ruat` 温升核验、`bench`、离线页面构建与 `validation/offline.mjs`）。测试分布：analysis 5、cli 1、foundation 10、guardrails 8、numerics 7、project 15、sparse 5、workspace 13，合计 64 项；Rust 单元测试 0 项。release CLI 为 `RUAT 0.3.9`。
- 温升验收：`verify` 输出 `pass`，T 通道 `max_abs=0`、`failures=0`；`sample … T linear 0.75` 为 20.375 °C。RC 基线仍为 `pass`、501 个采样点、3 个检查、5 ms 时 4.966310264990419 V。
- 已知边界见 [FOUNDATION.md](FOUNDATION.md)：实数/复数矩阵与 CSR/CG 已实现，但没有自适应或隐式求解器、事件调度、PID 工具箱或通用电路拓扑求解；脚本仍不支持控制流、函数定义和一般广播。
- 待办（下一阶段不变）：V0.4.1-01 最小信号图测试尚未开始。`docs/VALIDATION.md` 保留 v0.3.0 与第一阶段的 44 项基线作历史记录，本版 64 项记录见上。

### 2026-12-14 · V0.4.0 至 V0.4.5 · v0.4

- 先建立 `projects/minimal.graph` 与 `src/graph/tests.rs`，再实现 `src/graph`、`src/ode.rs`、`src/control.rs`、`src/diagnostic.rs`、`src/main.rs` 和明确时间轴的波形导出。新协议 `ruat-graph 1` 与 ruat 1/2、ruat-workspace 1/2 分离，避免强迫无状态图进入旧方程。没有新增依赖。旧表达式和 trace 仍仅检查量纲，不能把换标签当作 Hz / rad/s 换算。
- 最小图实跑 2000 mV × 3 得 6 V。双采样率负反馈从 0 到 12 ms 共 9 点，2 ms / 3 ms 任务分别执行 7 / 5 次。release 入口 `graph projects/digital.graph 新目录` 返回 unchecked / 3，`sample 新目录/waveforms.csv output hold 0.006` 得 3 V；同名输出目录被拒绝。单独运行图不宣称参考验证通过。
- 明确试算与一次提交分界。独立回归发现 RK4 正好跨零时的抵消残差会漏报边界事件，现按局部尺度及方向判定，并验证反向、极小值与不应触发的情形。`graph projects/reset.graph` 实测在约 0.5、1.0 s 各重置一次。修正含 finite 或 unit 的标识符误判诊断；旧 CLI 文本协议保留。
- `cargo run --locked --offline --example acceptance` 实测 49 项检查、0 个失败点。RC 图 501 点，相对解析式的最大绝对误差约 1.546×10⁻¹⁰ V、1.546×10⁻¹³ A；RLC 图 3001 点，约 7.664×10⁻¹⁰ V、7.813×10⁻¹¹ A。另测直流电机、温升、水箱、弹簧阻尼和数字控制，参考与逐通道容差在 `validation/v04.rs`，不是设备实测。RLC 末点按旧方程 3000 × 10⁻⁵ 的二进制值保存，以便严格复用 CSV。
- Windows x64，Rust 1.100.1 GNU，Node 24.22.0：`cargo run --locked --offline --example quality -- --full` 返回 0。含 fmt、Clippy -D warnings、90 项测试（旧 64 + 20 单元 + 2 CLI + 4 集成）、七工程报告、release 构建、旧 RC、温升核验、基准、WASM 构建及 Node 离线测试。旧 RC 的末值仍为 4.966310264990419 V，温升曲线最大绝对误差 0。CLI 719872 B，离线页 391986 B；旧 RC 501 点基准预热 5 次、采样 30 次，中位数 78.7 µs、P95 108.9 µs，仅为本次环境观测。
- 未在此处实测 Linux、MATLAB 实机或桌面 GUI；未创建标签、合并或变更默认分支。换设备前请在目标分支验证提交或树内容。

### 2026-12-14 · V0.4.5 汇入 main 后核对交接入口

- 核对 `origin/main` 的 `085eb95` 及相同提交的 [GitHub Actions 门禁](https://github.com/yuchenmax88-wq/rust-matlab/actions/runs/49320369753)。旧的 `origin/v0.4` 已不在远端分支列表。此前原分支和本机网络状况保留为历史记录。
- 调整 `README.md`、`docs/CONTINUE.md` 和本页的接手入口。此条只记录交接修订，不新增计算验收结论或发布承诺。下一步按接续指南复跑独立验收及完整门禁。

### 后续记录模板

每次交接先更新顶部快照、下一步及勾选状态，再在模板上方追加记录。保留历史条目的原始结论，修正时说明依据。

```text
日期 / 阶段 / 任务编号 / 分支
已完成与涉及文件
本次决定及理由
实跑命令、环境、结果、未验证项
未完成工作、阻塞与恢复办法
下一步具体动作与通过标准
```
