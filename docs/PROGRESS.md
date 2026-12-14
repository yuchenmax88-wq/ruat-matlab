# RUAT 当前进度与交接记录

**当前：V0.4.5 信号流、求解器、控制与七工程验收已在 Windows 本机通过。** 先在 `v0.4` 复跑 `cargo run --locked --offline --example acceptance`，再按下方[完整门禁](#v04-执行清单)复核。下一阶段为 V0.5 原生工作台，尚未启动。

[换设备步骤](CONTINUE.md) · [完整路线图](ROADMAP.md) · [工程文件与数据库](PROJECT.md) · [验收记录](VALIDATION.md) · [协作约定](../AGENTS.md)

## 当前快照

| 项目 | 交接状态 |
|---|---|
| 最近更新 | 2026-12-14，V0.4.5；从 V0.3.9 · 9293534 派生，当前提交通过 `git log -1` 获取 |
| 开发分支 | `v0.4`。本轮仅限该分支，不改 `main`。默认入口可能仍指向旧版，请核对 `origin/v0.4` |
| 已验收功能基线 | [信号图协议与控制接口](GRAPH.md)、[七工程与独立参考](ACCEPTANCE.md)、[旧基础层](FOUNDATION.md)。90 项 Rust 测试、49 行独立验收检查，release 与旧版离线页面通过 |
| 当前进行中 | 工程实现与本机验收已完成。远端状态以远端分支与提交实查为准，不由此文件推定 |
| 已知阻塞 | 本机连接 GitHub 的代理不可用；未改本地或全局网络配置，跨机接续前须确认目标分支内容 |
| 能力边界 | 原生 Rust 库和 CLI 的有界标量图、同类向量路由、低阶 SISO 和有向过零。没有拖拽画布、通用 DAE、工业实测认证或 MATLAB 运行时。旧网页未增加图编辑器 |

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

完整门禁：`cargo run --locked --offline --example quality -- --full`。后续 V0.5 首项建议先做原生 Windows 工程树的只读模型视图，沿用现有库接口，核对桌面和 CLI 结果后再扩展编辑。V0.5 至 V2.0 范围见[路线图](ROADMAP.md)。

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
