# RUAT 验收记录

## V0.8.0 · 物理电路的源码验收

[v0.8.0 验收与公开复算](V08-ACCEPTANCE.md)区分求解器的原始物理约束、独立数值参考与命令输出状态。新版电学验收中，原方程、原信号图和新拓扑 RLC 在相同的 3,001 个时间点核对电压与电流；还核对带符号源功、直接电阻热和储能。稀疏验收是指定无源直流拓扑的结构与正确性检查，不是性能基准。依据本版本源码的托管 CI 和 Windows 便携交付验证另行记录。

## 旧版本验收记录

V0.7.0 的同包桌面、画布、同一 GraphSession 示波、一级子系统和独立 HTML 结果见 [V0.7 验收边界与复现](V07-ACCEPTANCE.md)。本次本地验收时，V0.7.0 的远端 CI 尚待对同一提交核验。以下各版本记录保留原验收时点。

本次验收的 Windows 工件为 RUAT 0.6.0。见 [V0.6 验收边界与复现](V06-ACCEPTANCE.md)：Rust 193 项通过、1 项压力测试未运行；同包复跑 V0.5、科学二维和三维以及原值、刷新和归档专项。本次本地验收时，V0.6.0 的远端 CI 尚待对同一提交核验。历史版本结果单列如下。

RUAT 0.5.0 的 Windows 工作台、CLI 和旧离线网页各自的验证范围见[V0.5 验收边界](V05-ACCEPTANCE.md)。模型工程与独立的 RUAT 原生脚本分开验收。[CI 49329439663](https://github.com/yuchenmax88-wq/rust-matlab/actions/runs/49329439663)仅对应 [V0.4.6 历史提交 `f1076c1`](https://github.com/yuchenmax88-wq/rust-matlab/commit/f1076c13392e231f8994b0c5c5332270a51e9c4e)，不作为 V0.5 证据。历史[补丁记录](PROGRESS.md#v046-补丁范围)和[七组工程的独立参考](ACCEPTANCE.md)保留；复算旧工程使用 `cargo run --locked --offline --example acceptance`。

## RUAT 0.3 历史记录

> 以下为 v0.3.0（44 项测试、release CLI 524800 B）的旧验收快照，保留作历史基线；0.3.9 的复现命令、64 项测试与离线验证结果见 [docs/PROGRESS.md](PROGRESS.md) 的“V0.3.9 基础层提交前核对”与 [docs/FOUNDATION.md](FOUNDATION.md)。

2026-12-14，Windows x64，Rust 1.100.1 stable GNU。CLI 只依赖 Rust 标准库，发布构建 524800 字节。内嵌 WebAssembly 的单文件离线工作区约 320 KiB。不同工具链及换行设置可能影响文件大小。

```sh
cargo fmt --check
cargo clippy --offline --locked --all-targets -- -D warnings
cargo test --locked --offline
cargo build --locked --offline --release
cargo run --offline --locked --example offline
node validation/offline.mjs
```

离线页面构建前需安装 wasm32-unknown-unknown 目标。最后一项使用 Node.js 读取生成页面内的真实 WebAssembly 模块并执行，无 npm 依赖。普通运行不需要 Node.js。

- 44 项 Rust 测试包括 29 项原有回归测试和 15 项工程测试。覆盖批量验证、审核状态、模型绑定、快照移机复算、工作区恢复、参数扫描、异常输入和拒绝覆盖。
- RC、RL、RLC 模板绑定到设备库后，三个完整波形 CSV 与原版外置参数表计算结果逐字节一致。旧模型测试继续逐点对照解析解。
- [内置 RC 工程](../projects/filter.ruat) 在 5 ms 输出 4.966310264990419 V。按[联合扫描示例](PROJECT.md)遍历六个工况，末端电压相对解析解的最大绝对误差约 1.42 × 10⁻¹¹ V。
- 离线页面测试包含 CSV、拟合、工程与独立工作区的读写往返、历史不重放和错误报告。浏览器人工界面检查覆盖内置 RC 工程、波形、三个参考点及时间常数矩阵。

本轮只核对理想元件算例和合成数据。未进行实物设备验证或与 MATLAB 的直接性能比较。

---

# 第一阶段测试记录

2026-12-14，Rust stable 1.100.1，Linux x86_64。离线构建，无第三方 Cargo 依赖。该记录只对应仓库内的第一阶段实现。仿真数据来自理想模型，未使用实物采样。

## 解析对照

[数值测试](../tests/numerics.rs)用闭式解逐点检查每个输出。表内是绝对误差的最大值。命令行的工程级 check 只核验单独指定的 10 个参考点，二者作用不同。

| 工程 | 步长 | 时刻数 | 最大电压误差 | 最大电流误差 |
|---|---:|---:|---:|---:|
| RC | 10 μs | 501 | 1.546 × 10⁻¹⁰ V | 1.546 × 10⁻¹³ A |
| RL | 50 μs | 501 | 3.710 × 10⁻¹⁰ V | 3.710 × 10⁻¹¹ A |
| RLC | 10 μs | 3001 | 7.664 × 10⁻¹⁰ V | 7.813 × 10⁻¹¹ A |

三组共 4003 个时刻，两个通道共 8006 个值。RC 零初态响应满足 τ=RC，Vc=Vin(1−exp(−t/τ))。RL 满足 τ=L/R，I=Vin/R × (1−exp(−t/τ))。欠阻尼 RLC 的参考式如下，α=R/(2L)，ω=√(1/(LC)−α²)。

```text
Vc(t) = Vin × [1 − exp(−αt) × (cos(ωt) + α/ω × sin(ωt))]
I(t)  = Vin / (Lω) × exp(−αt) × sin(ωt)
```

RC 在同一终点从 16 步加密至 32 步，误差比 16.42，符合四阶方法的预期趋势。该结果不能推广到刚性、非光滑、强非线性或任意长时仿真。

## 复现

```sh
cargo fmt --check
cargo clippy --offline --locked --all-targets -- -D warnings
cargo test --locked --offline -- --nocapture --test-threads=1
cargo build --locked --offline --release
```

- 数值测试 7 项，含全曲线、非自治方程、收敛趋势、状态更新顺序与更换元件后的验证失败。
- 输入边界与输出转义 8 项，含无效单位、重复 ID、非有限数、除零、嵌套上限和 Windows 换行。
- 命令行集成 1 项，覆盖四种返回状态与禁止覆盖输出目录。
- 发布模式的 Linux x64 命令行程序约 381 KiB，Windows x64 GNU 交叉编译程序约 352 KiB。尺寸随工具链而变，未计入桌面界面。
- Windows 目标编译通过。测试环境里的 Wine 自身初始化失败，未验证 Windows 实机运行。Windows 上安装 Rust stable 与相应链接工具后，双击 run-demo.cmd 可重建、运行测试并打开 RLC 报告。
