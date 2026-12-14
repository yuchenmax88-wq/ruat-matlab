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
