# ruat-matlab

用 Rust 自研的轻量级科学计算与系统仿真项目。第一阶段可读入带单位的元件参数，执行显式微分方程，导出波形并自动核对参考点。只使用 Rust 标准库。

**当前范围**　命令行、外部参数表、显式方程、固定步长 RK4、离线报告。尚不支持 MATLAB 的 .m 文件、Simulink 的 .slx 文件、拖拽建模或通用电路网表。

## 运行第一个工程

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
- [测试记录](docs/VALIDATION.md) 包含 16 项测试的复现方法、误差与 Windows 验证边界。

## 研究与路线

[工程调研](docs/RESEARCH.md) · [分阶段计划](docs/ROADMAP.md) · [MIT 许可证](LICENSE)

阶段 0 已完成调研，阶段 1 已完成最小仿真链路。下一阶段将开发矩阵运算与数学工作区，使计算结果可直接用作仿真参数。
