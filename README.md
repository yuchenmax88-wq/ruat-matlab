# RUAT · Rust 科学计算与仿真工作台

**用 Rust 在本地完成计算、绘图和工程仿真。** RUAT 将数值脚本、带单位的模型、工程数据和结果保存在可复算的流程里。Windows 原生工作台、命令行和单文件离线工作区共用 Rust 计算内核。运行不需要账号、网络或 MATLAB。

[快速上手](#快速上手) · [v0.7.0 验收与支持范围](docs/V07-ACCEPTANCE.md) · [当前进度](docs/PROGRESS.md) · [研发路线图](docs/ROADMAP.md) · [MIT 许可证](LICENSE)

## v0.7.0 能做什么

| 场景 | 当前已发布的能力 |
| --- | --- |
| 科学绘图 | 10 类二维图和 5 类光纤三维视图。受支持的图型可导出 PNG / SVG，保留真实极值、单位与缺测断口。 |
| 数据分析 | 导入 CSV、显式列映射的分隔文本和受限 XLSX。用原始观测做拟合与平滑，不把绘图补点当实测；普通本机 CSV 可手动刷新或显式开启限时监看。 |
| 光纤测温 | 按原始行列选择时间、距离和温度，将选区保存为 `.rusp`。移走源 CSV 后仍能离线重开、复算和出图。 |
| 模型与控制 | 运行有界的原生信号图及 RC、RL、RLC 等方程示例，支持 PID、混合采样、事件与求解边界单步；可用保存的参考值核对结果。 |
| 原生画布与示波 | 拖动并连接信号块、多选复制、另存和重开工程；在示波页按同一次求解暂停、继续、单步并导出曲线。受支持的一级子系统可有多个独立状态实例。 |
| 工作台与工程数据 | 多标签原生脚本、变量与矩阵查看、草稿恢复，以及工程另存、重开和 CLI 复算。已绑定参数可查看单位、来源、修订和审核信息。 |

> **范围说明**　各图型、输入规模和数值边界见[验收表](docs/V07-ACCEPTANCE.md)。`.m` 是 RUAT 的原生数值脚本子集。子系统只支持将一个符合条件的块按一个类型化输入和输出进行分组，不支持嵌套、子系统内事件编辑或已存旧画布的自动迁移。浏览器离线工作区没有原生画布；拓扑物理网络和 MATLAB / Simulink 文件交换尚不在本版。

## 快速上手

### Windows 工作台

已有便携 ZIP 时，请完整解压后打开 `RUAT.Workbench.exe`，把 `ruat.exe` 留在同一目录。需要 **Windows x64 + .NET Framework 4.8 或更新版本**。从源码构建请参考[便携包说明](docs/PORTABLE-WINDOWS.md)，复验与校验值见 [v0.7.0 验收](docs/V07-ACCEPTANCE.md)。

建议先从模型库打开 RC 示例，另存一份再修改参数，重开后复算。体验可视化建模时，可打开一个原生信号图，点「编辑画布」，连接模块后在「示波」里查看实际运行。想试科学绘图，可在工作台的科学绘图区导入[合成光纤宽表](tests/v06_legacy_native_wide.csv)，或导入自己的数据并明确选择时间列、读数列与单位。

### CLI：复算一个信号图

安装 Rust stable 和本机链接工具，然后在仓库根目录运行：

```sh
cargo run --locked --offline -- graph projects/minimal.graph
cargo run --locked --offline --example acceptance
```

第一条计算 **2000 mV × 3 = 6 V**。该示例没有独立参考，正常返回 `unchecked`（退出码 3）。第二条核查七组理想工程，共 49 项独立数值对照。更多示例：[双采样率反馈](projects/digital.graph) · [阈值重置](projects/reset.graph) · [RLC 方程](projects/rlc.ruat)。

### 单文件离线工作区

```sh
rustup target add wasm32-unknown-unknown
cargo run --locked --offline --example offline
```

用浏览器打开 `target/RUAT.html`。构建前需要安装编译目标，生成后的 HTML 可离线使用，不需要启动本地服务。

## 从一个例子继续

- **工程与设备数据**：[RC 参数和参考点](projects/filter.ruat) · [版本锁定、批量审核与联合扫描](docs/PROJECT.md)
- **数值脚本与矩阵**：[工作区与支持语法](docs/WORKSPACE.md) · [电阻拟合](examples/fit.m) · [线性方程](examples/solve.m)
- **控制与仿真**：[端口、单位与调度](docs/GRAPH.md) · [工程格式与外部验证](docs/FORMAT.md) · [MATLAB 对照范围](docs/PARITY.md)
- **完整质量门禁**：`cargo run --locked --offline --example quality -- --full`。v0.7.0 的同一 Windows 候选通过 273 项 Rust 测试；已有的千万行压力测试未在该轮运行。保存、重开和参考比较的实测口径见[本版验收](docs/V07-ACCEPTANCE.md)。

## 路线图

v0.6.0 聚焦科学绘图、原始观测分析和光纤归档；v0.7.0 建立原生画布、真实示波和一级类型化子系统。**下一站 v0.8 聚焦电路与物理网络**，独立文件交换模块仍按路线图推进。已发布能力与开发中功能分开记录，见[进度](docs/PROGRESS.md)与[完整路线图](docs/ROADMAP.md)。

## English

RUAT is a lightweight, offline scientific computing and engineering simulation workbench built around a Rust numerical core. Version 0.7.0 adds a native Windows signal canvas, a live Scope and bounded single-level typed subsystems. The CLI, standalone offline HTML and scientific analysis tools remain available. See the [v0.7.0 acceptance notes](docs/V07-ACCEPTANCE.md) for supported workflows and reproducible checks. Distributed under the [MIT License](LICENSE).
