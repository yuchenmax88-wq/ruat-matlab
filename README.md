# ruat-matlab

**继续开发**　[当前进度与下一步](docs/PROGRESS.md) · [换设备或会话](docs/CONTINUE.md) · [V0.4 至 V2.0 路线图](docs/ROADMAP.md) · [Codex 协作约定](AGENTS.md)

> 这是默认分支 `main`，下文介绍本分支代码。接续开发前，先按[进度入口](docs/PROGRESS.md)定位已同步的开发分支。

RUAT 0.2 是用 Rust 自研的轻量科学计算与仿真工作区。标量、实矩阵、仿真和验证共用一个数值库。基础命令行仅依赖 Rust 标准库。可选的离线工作区用浏览器显示脚本、矩阵、曲线和检查结果。

## 先试一次拟合与仿真

在项目根目录执行以下命令，安装 Rust stable 和本机链接工具后即可运行。脚本从五组电流、电压合成数据求出 Rfit，传入电路对应的电阻条目，然后运行 RC 仿真。结果保存在新目录 fitted-rc，打开 report.html 即可查看。输出目录已存在时改用新名称。

```sh
cargo run --offline --locked --release -- run data/catalog.tsv projects/rc.ruat fitted-rc --bind examples/fit.m R1k Rfit
```

**离线图形工作区**　安装 WebAssembly 编译目标后，运行构建命令并用浏览器打开 target/RUAT.html。这个独立文件包含 Rust 计算内核和自研界面。无需本地服务器，可编辑和运行脚本，导入 CSV，查看变量，下载波形和 JSON。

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
- [MATLAB 对照方案、实测误差和耗时](docs/PARITY.md)
- [电阻拟合](examples/fit.m) · [线性方程](examples/solve.m) · [衰减振荡](examples/signal.m)

**兼容范围**　目前支持部分实数矩阵脚本、显式微分方程、固定步长 RK4。完整 .m 语言、Simulink 的 .slx 文件、拖拽建模和通用网表求解尚未实现。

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
- [测试记录](docs/VALIDATION.md) 包含 16 项测试的复现方法、误差与 Windows 验证边界。

## 研究与路线

[工程调研](docs/RESEARCH.md) · [分阶段计划](docs/ROADMAP.md) · [MIT 许可证](LICENSE)

阶段 0 已完成调研，阶段 1 已完成最小仿真链路，阶段 2 已完成基础数学工作区。后续版本的验收情况见[开发进度](docs/PROGRESS.md)。
