# RUAT 0.3.9 基础层与验收边界

[进度](PROGRESS.md) · [验收证据](VALIDATION.md) · [工作区](WORKSPACE.md) · [工程协议](PROJECT.md) · [自动检查](../examples/quality.rs)

## V0.3.1　职责与依赖

| 层 | 入口 | 约束 |
|---|---|---|
| 数值、单位和资源 | [Matrix](../src/matrix.rs)、[Numeric](../src/numeric.rs)、[数组运算](../src/array.rs)、[CSR](../src/sparse.rs)、[Unit](../src/units.rs)、[限制](../src/limits.rs) | 只接收数据，错误通过 Result 返回 |
| 脚本与模型 | [脚本](../src/workspace.rs)、[模型](../src/model.rs)、[表达式](../src/expression.rs)、[求解器](../src/solver.rs) | 脚本事务提交，显式模型在编译期校验量纲，时间循环只访问数值槽 |
| 工程与数据 | [数据库](../src/database.rs)、[工程](../src/project.rs)、[波形](../src/signal.rs)、[误差](../src/validation.rs) | 原始数据、审核、快照、仿真结果与独立参考分开保存 |
| 适配器 | [CLI](../src/main.rs)、[波形命令](../src/analysis.rs)、[离线桥接](../ui/bridge.rs) | 文件、进程、浏览器交互停留在边界。核心函数不访问用户目录、网络或界面 |

当前 Cargo 核心及 CLI 仅使用标准库，禁止 unsafe 代码。网页适配器单独编译，使用 Rust 2024 要求的 `#[unsafe(no_mangle)]` 导出三个唯一的 ABI 名称，无手写裸指针读写。网页运行无需服务器。后续原生窗口、文件编解码等如需系统绑定或第三方库，先评审许可、维护、体积、离线构建、平台隔离和回退路径。需要 unsafe 的平台封装必须独立审查并记录安全条件。此次未引入第三方 Rust 依赖，也没有实现桌面窗口。

## V0.3.2　统一实数和复数入口

`Numeric` 保存一份实部矩阵，复数另有同形虚部，分量均为有限 f64。`Workspace::numeric` 返回带类型的值，`get` 只接受实数。脚本中的实数不会隐式转为复数求根，需显式写 `sqrt(complex(-4,0))`。复数除法先缩放，左除构造实分块矩阵后复用现有消元或 QR，分块矩阵同样受元素限制。频响示例的角频率为 1000 rad/s 时，H 为 0.5 − 0.5i，幅值为 1/√2，相位为 −π/4。

`examples/frequency.m` 可以从 CLI 或离线工作区运行。`H'` 共轭转置，`H.'` 和 `transpose(H)` 只转置。复数函数范围和存档见[工作区](WORKSPACE.md)。

## V0.3.3　物理量纲和换算

`Dimension` 的七个指数依次是 kg、m、s、A、K、mol、cd。每项绝对值至多 64。`Unit` 另存比例和偏移，设备参数、初态和扫描值进入模型前转换成相干 SI 数值。输出按 trace 单位转换，check 参考与绝对容差同样用输出单位。原始参数保留输入值与单位。更换 trace 单位时须独立换算参考数据，工具不会自动改写参考值。

- 支持 `kg*m/s^2`、`N/m^2`、`V*A`、`J/K`、`W*s/K` 等无空格乘除式，按从左到右解释，幂为有符号整数。没有括号。常用导出单位及前缀表以 [units.rs](../src/units.rs) 为准。`m` 与 `M` 大小写敏感，微可写 u、µ 或 μ。
- 角度 deg 按 π/180 换算到 rad。摄氏度 degC、华氏度 degF 仅可单独表示绝对温度。温差和复合温度单位写 K。系统只检查量纲，无法识别每个同维量的物理语义。
- 旧四列表保留相干 SI 契约。带前缀的设备使用版本库，例如 `R=1:kohm;C=1:uF`。工作区变量无单位，绑定到旧表须自行提供该条目的数值单位。

## V0.3.4　独立数值验证

`Tolerance::compare` 逐点检查 |实际值 − 参考值| ≤ ABS + REL × |参考值|。容差非负且有限。返回最大绝对误差、均方根误差、最大误差下标、失败数、首个失败下标，索引从零起。`observed_order` 使用两个正误差的对数差除以步长比的对数。零误差不伪造阶数。模型原有 check 等价于 REL=0。

理想绝热物体的热容为 2 J/K，输入恒功率 1 W，初温 20 °C，由能量守恒可得 T(t) = 20 + t/2 °C。[验收曲线](../validation/heating.csv) 按这个公式列出。以下命令在仓库根目录执行，输出目录必须尚未存在。

```sh
cargo run --offline --locked --release -- run data/thermal.tsv projects/heating.ruat out-heat
cargo run --offline --locked --release -- verify out-heat/waveforms.csv validation/heating.csv 1e-10 0
cargo run --offline --locked --release -- sample out-heat/waveforms.csv T linear 0.75
```

第三条得到 20.375 °C。`verify` 要求相同时间点、通道名及单位，列可换序。不隐式插值或猜测单位。每个通道使用相同的 ABS 和 REL，混合量纲时需谨慎指定绝对容差。匹配为 pass / 0，误差超限为 fail / 1，结构或数值非法为 error / 2。与自己的输出对照只能检查传输一致性。

## V0.3.5　稀疏矩阵与线性求解

`CsrMatrix::from_triplets` 接收从零起算的坐标，按行列排序，合并重复值并移除精确零。支持转置、稀疏乘稠密矩阵、受限转稠密及单列共轭梯度法。`solve_cg` 要求实对称正定矩阵，检查精确对称、正对角和迭代方向的正曲率。返回前重新以原矩阵计算 ‖Ax−b‖₂/‖b‖₂。零右端返回零解。检查不能证明任意输入正定。错误或超限时不返回成功解。

脚本使用从 1 起算的三列实数表 T，每行依次为行号、列号和值。`spmv(T,n,B)` 和 `cg(T,n,b)` 构造 n 阶方阵。脚本 CG 相对容差 1e-10，迭代上限取 n 和工作预算允许次数的较小者。详见 [sparse.m](../examples/sparse.m)。工作区保存坐标表和稠密结果，当前没有通用稀疏变量或稀疏直接分解。

## V0.3.6　时间序列与波形

`Waveforms::from_run`、`new`、`parse_csv` 共用一个严格递增、可非均匀的有限秒轴和 1 至 12 个等长实数通道。CSV 首列 `time_s`，其余为 `名称_单位`，用最后一个下划线分隔。名称唯一。`Signal` 借用时间和通道数据，支持单点取样、批量重采样和梯形积分。`hold` 取最近的左侧样本，精确命中返回该点。`linear` 在相邻两点间线性插值。两者都拒绝外推。积分值的单位为通道单位乘秒，计算涉及绝对温度时先选好温标。

## V0.3.7　容量与性能

| 资源 | 当前上限或口径 |
|---|---|
| 单个稠密矩阵、工作区 | 100000 个位置，工作区累计 200000 个 f64，复数占两个分量 |
| CSR | 每维 100000，Rust 坐标输入 300000 项，脚本坐标表另受稠密大小限制 |
| 线性代数与脚本 | 单次实矩阵乘法、求解或一次 CG 请求的估算预算 4000 万。脚本累计 2 亿，按形状估计乘法、幂、求解及中间结果成本 |
| 仿真与扫描 | 100001 个采样点，64 状态，12 通道。模型与扫描的槽位数乘步数分别限 3000 万与 6000 万，扫描至多 4096 组 |
| 波形 | CLI 读取每份 CSV 至多 64 MiB。离线页面展示的仿真总点数至多 25 万 |

这些上限用于提前拒绝昂贵请求，并非进程内存或时长的硬上限。`cargo run --locked --offline --release --example bench` 预热 5 次、采样 30 次，报告中位数与 P95。CSR 按实际缓冲区容量统计，稠密大小按元素数推算，不等同于进程峰值。比较时记录平台、编译选项、规模和结果校验。

## V0.3.8　AI 研发和自动检查

对人和 AI 采用相同的[研发约定](../AGENTS.md)。新求解器需提交独立解析轨迹、收敛或容差收紧实验、适配该算法的难例和失败诊断。数据候选从 pending 开始。不能为通过检查自动放宽容差、更新基准或删除失败算例。修正错误基准需独立依据与评审记录。

`cargo run --locked --offline --example quality -- --full` 运行格式、Clippy、Rust 回归、发布构建、工程和温升曲线核验、基准、网页构建与内嵌 WASM 测试。省略 `-- --full` 只跳过网页构建和 Node 验证。CI 与本地使用相同入口。GitHub 托管环境需联网准备工具链，编译和计算使用离线模式。

## V0.3.9　迁移和发布边界

旧 `ruat 1`、`ruat 2`、`ruat-workspace 1` 和纯实数 JSON 保持可读。含复数的工作区升级为 `ruat-workspace 2` 与 JSON schema 2，旧版程序不能读取这种快照。含新版单位的工程也需要新版解析器。Rust 库调用方注意 `Workspace::variables()` 的值类型改为 Numeric，可通过 `as_real()` 显式检查，或继续使用 `Workspace::get` 读取实数。CLI 的仿真 JSON schema 1、退出码及 `unchecked` 含义不变。波形仍单独保存在 CSV。

下一阶段从最小信号图开始。当前没有自适应或隐式求解器、事件调度、PID 工具箱或通用电路拓扑求解。实验数据和跨产品对照边界见[验收记录](VALIDATION.md)。
