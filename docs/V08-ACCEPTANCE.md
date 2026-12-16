# RUAT v0.8.0 · 拓扑电路验收与支持边界

本版的电路入口是原生命令行 `ruat physics FILE [NEW_OUTPUT_DIR]`。用 `ruat-physics 1` 文本声明节点、参考点、元件、端子方向、单位和初态，求解器据拓扑生成方程。**没有新增物理连线画布**。旧的信号图和手写方程仍是各自的入口。已有分阶段物理说明中的“候选”与“不改变版本”描述该阶段当时的范围，不是本版的支持总表。

## 支持范围

| 分析 | 接受的模型与边界 |
| --- | --- |
| [直流动态 RC / RL / RLC](PHYSICS-DC-RECOVERY-P0.md) | 固定正电阻、理想独立直流电压源，至多一个独立 C 和一个独立 L，至少有一个储能元件。给定有向初值；在满足约束时支持无源无损并联 LC。 |
| [单正弦电压源](PHYSICS-AC-RECOVERY-P0.md) | 显式偏置、峰值、频率和相位；只接受一只理想正弦电压源，且仅限纯电阻或各一个独立 C/L 的 RLC 模型。是有界时域计算，不是扫频或任意混合。 |
| [电压控制](PHYSICS-CONTROLLED-DC-RECOVERY-P0.md)和[电流控制](PHYSICS-CURRENT-CONTROLLED-DC-RECOVERY-P0.md) | 有界静态直流 VCVS、VCCS、CCVS、CCCS；电流控制只引用显式命名的理想电流探头。电压控制端不加载被测节点；不支持把这些器件任意组合到暂态模型。 |
| [理想探头](PHYSICS-IDEAL-SENSORS-RECOVERY-P0.md)与[固定开关](PHYSICS-FIXED-DC-SWITCHES-RECOVERY-P0.md) | 高阻电压探头不导电、不提供参考；电流探头为带方向的理想零电压支路。开关声明时固定 `open` 或 `closed`：开路不导电，闭合为理想零电压支路。不支持定时、事件或状态触发开关。 |
| [Shockley 二极管](PHYSICS-SHOCKLEY-DC-RECOVERY-P0.md)与[互易 Ebers–Moll NPN](PHYSICS-BJT-NPN-RECOVERY-P0.md) | 分开的有界非线性直流模式。二极管为一只显式参数器件；NPN 限接地发射极，基极与集电极各经一个正电阻由各自独立理想偏置供电。NPN 审计三只端子的有向电流和功率。不支持击穿、动态电荷、温度、晶体管暂态或任意器件混合。 |
| [后向 Euler](PHYSICS-DAE-BE-RECOVERY-P0.md) | 显式 `analysis dae-be`，限正则指数 1 的有界 RLC；用原始物理约束验证初值和每步。数值耗散单列，不计作电阻热。不是通用 DAE 或自动求解器。 |
| [稀疏无源直流](PHYSICS-SPARSE-DC-RECOVERY-P0.md) | 显式 `analysis sparse-dc`，仅固定正电阻与独立定值理想电压源；理想电压约束为森林，消元后只对实对称正定商矩阵做 CSR/CG，不回退至稠密矩阵。不是通用稀疏 MNA 或电网潮流。 |

输出目录必须是尚不存在的普通本地目录。完成时写入 `result.json`、`waveforms.csv`、`audit.csv`；已有目标不覆盖。没有输出目录时只打印 JSON。完成的物理计算返回 `unchecked`（退出码 3），表示这类输入没有内嵌独立参考，**不是通过验收的标记**。验收分别用独立参考和原始节点/端子关系核对实际输出。悬浮节点、约束秩/一致性问题、非线性范围或未收敛各有诊断；程序不会靠隐藏电导、重置初态或换一个未经声明的求解器给出结果。

## 已核验的代表性口径

- RLC 对照：原方程、原信号图与拓扑生成的电路共用 **3,001 个相同的时间点**，按整段电压与电流对照，不只检查末值。电压与电流参考、原始节点电流守恒、带符号源功、`R I²` 电阻热和储能分别核对。
- 稀疏无源直流：32 × 32 电阻网格例收缩后有 **960 个未知量、4,676 个 CSR 非零项**。验证原始物理支路、参考节点电流守恒和能量；这些是该模型的规模结构，而非耗时、内存上限或平台性能结论。
- 静态器件按原始方向核对电压、电流、吸收与交付功率；二极管、NPN 的器件耗散与电阻热分开。用独立解析或数值参考核对有界正反例，并检查既有路径的结果与拒绝行为。拒绝结果不应被正常发布。

## 公开复算

安装 Rust stable（包含 `rustfmt`、`clippy`）和本机链接工具，在仓库根目录执行：

```sh
cargo build --locked --offline --release --bin ruat
```

将以下公开算例保存为 `rlc.physics`。末时刻按原方程时钟的实际二进制浮点表示显式写出；没有插值或对齐吸附。

```text
ruat-physics 1
time 0.00001 s 0.030000000000000002 s
ground G
node Supply
node N1
node N2
voltage Drive Supply G 5 V
resistor R Supply N1 4 ohm
inductor L N1 N2 10 mH 0 A
capacitor C N2 G 100 uF 0 V
```

用未存在的 `rlc-output` 目录复算，并显式处理 `unchecked` 的退出码：

```sh
code=0
./target/release/ruat physics rlc.physics rlc-output || code=$?
test "$code" -eq 3
```

查看 `rlc-output/waveforms.csv` 的 `Vc_V` 和 `IL_A`；`audit.csv` 保留每个时刻的原节点和有向支路量。`projects/rlc.ruat` 与 `projects/rlc.graph` 是仓库内可分别复算的旧方程和信号图，不是新文本语法的别名。

源码质量门禁：

```sh
cargo run --locked --offline --example quality -- --full --no-bench
```

完整门禁另需预先安装 `wasm32-unknown-unknown` 编译目标，并让 Node.js 可用；保留 Rust 检查、工程样例和独立离线 WASM/Node 验证，跳过计时示例。这不构成托管 CI 已通过的声明。没有本版 Windows 便携工件、实物系统、MATLAB 对照或速度优势的结论。旧工作台和便携 ZIP 的验收只见 [v0.7.0 记录](V07-ACCEPTANCE.md)。
