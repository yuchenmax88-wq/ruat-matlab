# 如何判断 RUAT 达到或超过 MATLAB 的使用效果

目标按任务验收。每个任务需要公开输入、合法范围、对照工具版本、误差、耗时、峰值内存及操作步骤。只有相同硬件、相同数据和可复现结果才能支持具体比较。不同系统的 CLI 启动时间和完整桌面产品的启动时间分开记录。

## 验收表

| 任务 | 结果验收 | 本次证据 | 下一次对照 |
|---|---|---|---|
| 线性方程组 | 输出形状一致，交换主元、多个右端项和奇异输入有测试 | solve.m 的方程残差为零 | 在实际 MATLAB 上运行同一脚本，保存版本和差异 |
| 电阻拟合和 RC 响应 | 拟合值、残差和参考波形一致，外部调用保留参数来源 | 1000 Ω，501 个时刻，3 个固定参考点通过 | 用独立测量数据比较导入、拟合、仿真及复算用时 |
| 信号计算 | 时间轴和 601 个波形值都可逐点比对 | 共用示例脚本，已做解析对照 | 增加 FFT、采样率与频谱归一化用例 |
| 图形建模 | 同一模型的图、方程、仿真结果可往返保存 | 当前只有方程与波形，尚无拖拽画布 | 第四、五阶段先验证 PID 与 RLC，测改参到重绘延迟 |
| 轻量化与 AI 验证 | 同一台电脑上比较完成同一任务的包体、进程内存和总时间。错误输入必须可诊断 | 本地单文件工作区，CLI 标准输出含结构化结果 | 测首次启动、预热和大数据集，分别记录 MATLAB 与 RUAT 的 CPU、线程与版本 |

## 可复现的对照

三个 .m 文件各自在同样的输入下比较结果。先在项目根目录执行以下命令。out 可以已经存在，三个输出子目录须为新目录。

```sh
cargo build --locked --offline --release
mkdir out
cargo run --locked --offline --release -- calc examples/fit.m out/fit
cargo run --locked --offline --release -- calc examples/solve.m out/solve
cargo run --locked --offline --release -- calc examples/signal.m out/signal
```

在 MATLAB 中将工作目录切至项目根目录，执行下列语句。参考脚本会逐元素比较 9 个指定变量，并检查形状。容差取绝对 1e-11 加相对 1e-10 乘参考值绝对值，适用于这三个示例。

```matlab
addpath('validation')
matlab_reference
```

当前环境没有 MATLAB，尚未取得这组跨产品对照结果。参考脚本用到 MATLAB 自带的 jsondecode、reshape、run。左除语义可查阅 [MathWorks 的 mldivide 说明](https://www.mathworks.com/help/matlab/ref/double.mldivide.html)。本项目在欠定、秩亏和数值不稳定情形选择报错，超出了已承诺的兼容范围。

## 本次测量

2026-12-14，Linux x86_64，AMD EPYC 9V74 虚拟环境，Rust stable 1.100.1，release 构建。

- 29 项自动化测试通过，含 16 项原有测试、13 项第二阶段测试。覆盖多右端项、QR 残差正交性、极端缩放、输入拒绝、事务回滚、CSV、参数绑定等。
- Linux 原生和 WebAssembly 对三个脚本的 1241 个标量值对照。拟合和方程示例一致，振荡示例最大绝对差 1.11 × 10⁻¹⁶。两端共用代码，此项仅检查跨平台一致性。
- Linux CLI 446488 字节，Windows x64 GNU 交叉构建 419840 字节。Windows 实机运行仍待验证。离线 HTML 约 234 KiB，包含编译后的计算内核。未测桌面 GUI 常驻内存。
- 执行 `cargo run --offline --release --example measure` 前先用 `cargo build --offline --release` 构建命令行。启动新的 CLI 进程，读入拟合脚本、参数表、RC 工程，执行计算、仿真和校验，读取 JSON 后退出。预热 5 次再测 100 次，耗时中位数 1.128 ms，第 95 百分位 2.865 ms。不含绘图、写报告、编译或第三方 AI 时间，受当前环境负载影响。
- 本地 Chromium 实测 1340 和 390 像素宽度，切换示例、导入 CSV、拒绝奇异输入、修改 Rfit 后提示偏离、恢复和下载 501 行波形。手机指的是视口模拟，未使用独立移动设备。
