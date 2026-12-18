# RUAT · Rust 科学计算与仿真工作台

**用 Rust 在本地完成计算、绘图和工程仿真。** RUAT 将数值脚本、带单位的模型、工程数据和结果保存在可复算的流程里。Windows 原生工作台、命令行和单文件离线工作区共用 Rust 计算内核。运行不需要账号、网络或 MATLAB。

[演示与截图](docs/demo/README.md) · [快速上手](#快速上手) · [v0.9.0 文件交换与验收](docs/V09-ACCEPTANCE.md) · [当前进度](docs/PROGRESS.md) · [研发路线图](docs/ROADMAP.md) · [MIT 许可证](LICENSE)

## v0.9.0 新增：有明确边界的文件交换

- **MAT Level 4**：离线读写二维有限实数、复数 binary64 稠密矩阵。**MAT Level 5**：离线读写未压缩的二维有限实数 binary64 稠密矩阵。不支持压缩 MAT v7、HDF5/v7.3 或稀疏数组。
- **MDL / SLX**：只导入已验证的标量链路到原生工程。独立 SLX 工具支持受限的 R2024b 三块直连模型，不支持任意 Simulink 项目。未知块可只读查看，不会被当作可运行模块。
- **FIG / MLX / PRJ**：受限坐标提取、代码段预览或项目定义元数据检查，不执行源脚本、回调或关联项目。

完整边界、Windows 便携包和合成复算见 [v0.9.0 验收](docs/V09-ACCEPTANCE.md)。格式适配器不依赖 MATLAB 运行时；独立 FIG、MLX、SLX 工具不在工作台 ZIP 内。

## RUAT 能做什么

| 场景 | 支持范围 |
| --- | --- |
| 科学绘图 | 10 类二维图和 5 类光纤三维视图。受支持的图型可导出 PNG / SVG，保留真实极值、单位与缺测断口。 |
| 数据分析 | 导入 CSV、显式列映射的分隔文本和受限 XLSX。用原始观测做拟合与平滑，不把绘图补点当实测；普通本机 CSV 可手动刷新或显式开启限时监看。 |
| 光纤测温 | 按原始行列选择时间、距离和温度，将选区保存为 `.rusp`。移走源 CSV 后仍能离线重开、复算和出图。 |
| 模型与控制 | 运行有界的原生信号图及 RC、RL、RLC 等方程示例，支持 PID、混合采样、事件与求解边界单步；可用保存的参考值核对结果。 |
| 拓扑电路（CLI） | 用节点、端子和带单位的元件声明生成电路方程，输出波形、原始节点与有向支路审计。支持有界 RC/RL/RLC、部分正弦、静态受控源与探头、固定开关、独立二极管与 NPN 模式，以及限定的后向 Euler 和稀疏无源直流。 |
| 原生画布与示波 | 拖动并连接信号块、多选复制、另存和重开工程；在示波页按同一次求解暂停、继续、单步并导出曲线。受支持的一级子系统可有多个独立状态实例。 |
| 工作台与工程数据 | 多标签原生脚本、变量与矩阵查看、草稿恢复，以及工程另存、重开和 CLI 复算。已绑定参数可查看单位、来源、修订和审核信息。 |

> **范围说明**　拓扑电路走独立的文本 CLI，不在画布上接物理元件；各分析只接受规定组合，见 [v0.8.0 验收](docs/V08-ACCEPTANCE.md)。绘图、原生画布和层级见 [v0.7.0 验收](docs/V07-ACCEPTANCE.md)。`.m` 是 RUAT 原生脚本子集；一级子系统限合格单块、单入单出，不支持嵌套、子系统内事件编辑或旧画布自动迁移。浏览器离线工作区没有原生画布。文件交换的支持范围见上文，不等于 MATLAB / Simulink 运行兼容。

## 快速上手

### Windows 工作台

使用 **v0.9.0 Windows x64 便携 ZIP** 时，请解压全部文件后打开 `RUAT.Workbench.exe`，并保留同目录的 `ruat.exe`。需要 **.NET Framework 4.8 或更新版本**。见[便携包说明](docs/PORTABLE-WINDOWS.md)和[可复现构建方法](docs/V09-WINDOWS-REPRODUCIBLE-BUILD.md)。

建议先从模型库打开 RC 示例，另存一份再修改参数，重开后复算。体验可视化建模时，可打开一个原生信号图，点「编辑画布」，连接模块后在「示波」里查看实际运行。想试科学绘图，可在工作台的科学绘图区导入[合成光纤宽表](tests/v06_legacy_native_wide.csv)，或导入自己的数据并明确选择时间列、读数列与单位。

### CLI：复算一个信号图

安装 Rust stable 和本机链接工具，然后在仓库根目录运行：

```sh
cargo run --locked --offline -- graph projects/minimal.graph
cargo run --locked --offline --example acceptance
```

第一条计算 **2000 mV × 3 = 6 V**。该示例没有独立参考，正常返回 `unchecked`（退出码 3）。第二条核查七组理想工程，共 49 项独立数值对照。更多示例：[双采样率反馈](projects/digital.graph) · [阈值重置](projects/reset.graph) · [RLC 方程](projects/rlc.ruat)。

### CLI：求解由节点和元件声明的电路

把[验收页中的公开 RLC 算例](docs/V08-ACCEPTANCE.md#公开复算)保存为 `rlc.physics`。离线构建后执行 `ruat physics rlc.physics rlc-output`，其中 `rlc-output` 必须是本地尚不存在的新目录。完成时生成 `result.json`、`waveforms.csv` 和 `audit.csv`；`unchecked`（退出码 3）只表示输入没有内嵌对照，不表示结果已通过独立验证。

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
- **不计时的完整质量门禁**：`cargo run --locked --offline --example quality -- --full --no-bench`。含 Rust 检查、工程复算及离线 WebAssembly / Node 验证，不运行计时示例。旧版同包的原生复验见 [v0.7.0 验收](docs/V07-ACCEPTANCE.md)。

## 路线图

v0.6.0 聚焦科学绘图、原始观测和光纤归档；v0.7.0 建立原生画布、真实示波和一级类型化子系统；v0.8.0 加入有界拓扑电路 CLI。后续计划与当前已验证范围分开，见[进度](docs/PROGRESS.md)和[路线图](docs/ROADMAP.md)。

## English

RUAT is a lightweight, offline scientific computing and engineering simulation workbench with a Rust numerical core. Version 0.9.0 adds bounded MAT Level 4/5 exchange, selected MDL/SLX import, and passive FIG/MLX/PRJ operations. This is not full MATLAB/Simulink compatibility. See the [v0.9.0 scope and verification](docs/V09-ACCEPTANCE.md). Distributed under the [MIT License](LICENSE).
