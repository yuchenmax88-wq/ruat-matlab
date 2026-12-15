# RUAT · Rust 科学计算与仿真

**继续开发**　[当前进度与下一步](docs/PROGRESS.md) · [换设备或会话](docs/CONTINUE.md) · [V0.4 至 V2.0 路线图](docs/ROADMAP.md) · [Codex 协作约定](AGENTS.md)

> **RUAT 0.6.0** 在 Windows x64 原生工作台加入科学绘图和原始观测分析。支持普通 CSV、显式列映射的分隔文本和受限 XLSX；可将选定光纤数据冻结为 `.rusp`，移走原文件后离线重开。支持范围、下载文件哈希和复验方式见 [V0.6 验收](docs/V06-ACCEPTANCE.md)。原有工程、工作区、同包 CLI 和独立离线 HTML 保留。

RUAT 用 Rust 自研轻量数值和仿真内核。桌面支持多标签、源稿诊断、有限的 Gain 属性与单格矩阵编辑，以及信号图的边界级单步；冻结工作区的单行实标量表达式预览不会修改保存的变量。模型工程与独立的 RUAT 原生脚本分开处理。可在多个标签打开和编辑受限 `.m` 脚本、另存新文件，在明确点击运行后由同一 Rust 工作区计算；打开、恢复和另存都不会执行脚本。运行 `ruat workbench help` 查看工程命令；桌面脚本支持范围见[验收边界](docs/V05-ACCEPTANCE.md)。旧 CLI 和轻量离线网页仍可使用；本版不包含通用拖拽建模、MATLAB 解释器或通用 DAE。

## 复算信号图

```sh
cargo run --locked --offline --example acceptance
cargo run --locked --offline -- graph projects/minimal.graph
```

第一条给出七组理想工况的逐通道 JSON 验收结果。第二条按不同单位计算 2000 mV × 3 = 6 V，无外部参考，正常返回 `unchecked`（退出码 3）。可将文件换成 [双采样率负反馈](projects/digital.graph) 或 [阈值重置](projects/reset.graph)，在文件名后加一个尚不存在的目录名导出结果和非均匀 CSV。详细的[端口、参数与调度规则](docs/GRAPH.md)包括已知边界。旧方程、工作区及离线网页入口不变。

## 复算独立工程与扫描参数

[filter.ruat](projects/filter.ruat) 已包含 RC 方程、设备版本、工作区变量和三个参考点。从仓库根目录运行下列命令，依次复算基准工程、查看保存的矩阵，并组合三种电阻与两种电容。

```sh
cargo run --offline --locked --release -- project projects/filter.ruat
cargo run --offline --locked --release -- resume projects/filter.ruat
cargo run --offline --locked --release -- grid projects/filter.ruat Stage.R:ohm=@resistances Stage.C:F=@capacitances
```

基准模型在 5 ms 时的电容电压约为 4.96631 V，三个参考点通过。联合扫描给出六组末值，各组仍需独立的参考值才能判定精度。详见[建立工程、批量审核数据和读懂扫描结果](docs/PROJECT.md)。

| 模板 | 演示设备 | 电源 | 实例参考值 |
|---|---|---|---|
| [RC 低通](models/rc.ruat) | Filter@1 | V5@1 | [rc.checks](validation/rc.checks) |
| [RL 线圈](models/rl.ruat) | Coil@1 | V12@1 | [rl.checks](validation/rl.checks) |
| [RLC 串联](models/rlc.ruat) | Resonator@1 | V5@1 | [rlc.checks](validation/rlc.checks) |

## 先试一次拟合与仿真

在项目根目录执行以下命令，安装 Rust stable 和本机链接工具后即可运行。脚本从五组电流、电压合成数据求出 Rfit，传入电路对应的电阻条目，然后运行 RC 仿真。结果保存在新目录 fitted-rc，打开 report.html 即可查看。输出目录已存在时改用新名称。

```sh
cargo run --offline --locked --release -- run data/catalog.tsv projects/rc.ruat fitted-rc --bind examples/fit.m R1k Rfit
```

**离线图形工作区**　安装 WebAssembly 编译目标后，运行构建命令并用浏览器打开 target/RUAT.html。这个独立文件包含 Rust 计算内核和自研界面。打开后默认显示 RC 工程。可离线打开和另存工程、恢复工作区、编辑脚本、导入 CSV、查看变量和下载波形。批量审核、模型打包和联合扫描通过 CLI 使用。

```sh
rustup target add wasm32-unknown-unknown
cargo run --offline --locked --example offline
```

**命令行工作区**　执行 `cargo run --offline -- repl`，输入矩阵表达式或运行示例。使用 :vars 查看变量，:history 查看历史，:quit 退出。

```matlab
A = [0 2; 3 4];
b = [2; 7];
x = A \ b
```

- [三种入口和支持的语法](docs/WORKSPACE.md)
- [0.3.9 基础层与边界](docs/FOUNDATION.md)
- [MATLAB 对照方案、实测误差和耗时](docs/PARITY.md)
- [电阻拟合](examples/fit.m) · [线性方程](examples/solve.m) · [衰减振荡](examples/signal.m)

**兼容范围**　工作区支持部分实数与复数矩阵脚本及 CSR 稀疏坐标运算和 CG；旧 `ruat 1/2` 方程使用固定步长 RK4，独立 `ruat-graph 1` 有[另外的求解器和事件选项](docs/GRAPH.md)。不支持完整 `.m` 语言、Simulink `.slx` 文件或通用物理网表求解。

## 独立运行方程模型

安装 Rust stable 和本机链接工具。Windows 用户可以在项目根目录双击 [run-demo.cmd](run-demo.cmd)，它会编译、测试三个演示工程并打开 RLC 报告。也可在终端执行以下命令。

```sh
cargo test --locked --offline
cargo run --locked --offline --release -- run data/catalog.tsv projects/rlc.ruat demo-rlc
```

打开 `demo-rlc/report.html` 查看波形。目录内还有原始采样表 `waveforms.csv` 和供外部 AI 使用的 `result.json`。再次运行请换一个新目录，或省略末尾的目录参数，只查看标准输出。

## 读懂仿真

[串联 RLC](projects/rlc.ruat) 在 5 V 阶跃下出现衰减振荡，3.2 ms 时电容电压约为 7.633 V。两个状态在同一求解阶段使用同一时刻的值。

```text
let VL = Vin - R * I - Vc
rate I = VL / L
rate Vc = I / C
```

- [元件表](data/catalog.tsv) 记录数值、单位和来源。演示值均为理想化参数。
- [RC](projects/rc.ruat)、[RL](projects/rl.ruat)、[RLC](projects/rlc.ruat) 使用同一套求解器，新增同类方程无需修改 Rust 源码。
- [工程格式与外部验证](docs/FORMAT.md) 说明如何接入自己的 AI、添加数据并区分验证失败和未验证。
- [测试记录](docs/VALIDATION.md) 包含 Windows 本机验收方法、误差与适用范围。

## 研究与路线

[工程调研](docs/RESEARCH.md) · [分阶段计划](docs/ROADMAP.md) · [MIT 许可证](LICENSE)

阶段 0 已完成调研，阶段 1 已完成最小仿真链路，阶段 2 已完成基础数学工作区。阶段 3 增加设备模型、数据审核、工程快照与联合扫描。后续计划见[信号流与控制路线](docs/ROADMAP.md)。
