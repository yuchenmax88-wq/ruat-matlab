# RUAT 0.4 · 信号图与控制系统

[运行示例](../projects/minimal.graph) · [完整工程与独立参考](ACCEPTANCE.md) · [交接](PROGRESS.md)

## 从一条连线开始

在仓库根目录编译。图在原生 CLI 运行，不需要联网、安装数值包或启动桌面窗口。

```sh
cargo build --locked --offline --release
target/release/ruat graph projects/minimal.graph
target/release/ruat graph projects/digital.graph out-digital
target/release/ruat sample out-digital/waveforms.csv output hold 0.006
target/release/ruat graph projects/reset.graph
cargo run --locked --offline --example acceptance
```

图命令独立计算，不附带断言，退出码 **3**、JSON 状态 **unchecked**；这不是数值验收。无效输入、求解失败或新目录已存在时为 2。可选的新目录包含 `result.json`（求解器、接受与拒绝步数、时钟计数、事件前后值、通道末值）和 `waveforms.csv`（真实秒轴，每个时刻一行）。数字示例在 6 ms 输出 3 V。验收命令用独立参考逐点判定，退出码为 0 / 1 / 2（通过 / 不符 / 错误）。请勿直接串接依赖退出码 0 的 shell 命令。

```text
ruat-graph 1
time 0.1 0.3
block y scope V
block triple gain V 3
block u constant mV 2000
wire triple y
wire u triple
```

无状态图同样可运行。以上四个时刻均输出 6 V。把 mV 换成 mA 将在 `wire u triple` 处报 G_TYPE，而不是猜测换算；将最后一行改成 `wire triple triple` 则指出直接环。

### 文件和接口

- UTF-8，首个非空非注释行是 `ruat-graph 1`。每行一条，`#` 后为注释，字段以空白分隔。新协议只表示信号图，不改变旧方程、数据库、工程包、脚本或工作区快照。
- `time DT END`：秒，DT>0，END≥0；起点 0，终点严格使用给定 END（必要时缩短末步）。输出包括基准网格、采样时钟并集、阶跃/脉冲边界和事件时刻，而非全部内部步。可选一条 `solver ...`，默认 rk4。
- `block ID KIND UNIT [ARGS...]`。ID 以英文字母开头，随后可含数字和下划线，最长 48 字节，区分大小写。UNIT 指该模块输出或观测单位；可省的只有方括号内参数，不能省略单位。参数必须有限。
- `wire 来源[.端口] 目标[.端口]`，端口按方向**从 0 开始**，默认 0；输出可扇出，输入必须恰有一个驱动。支持前向引用。直接依赖按拓扑顺序计算，相同优先级用 ID 字典序，直接环诊断列出具体连接。积分、延迟、D=0 的线性系统等状态输出可打断环；保持器在采样时直通，不能当延迟。
- `event 名称 积分器ID rising|falling 阈值 重置值`：只针对连续积分器自身的状态，数值按该模块单位。阈值和重置值必须不同。详见后文。
- Rust 入口：`ruat::graph::Graph::parse(text)?.run()?`；访问 `waves.time()`、`waves.signal(name)?`、`ticks`、`events`、`accepted`、`rejected`。编译后 `blocks()` 依计划顺序提供模块 ID、种类、参数、单位、端口形状与物理量类型、是否直通、周期和初值。输入初值已转 SI，状态空间内部初值由模型作者按定义给出。重复运行重置所有状态。
- 文本上限 256 KiB，每条有效语句 4096 字节，最多 512 个模块、4096 条连线、64 个连续状态、64 条事件规则、4096 条事件记录、1–12 个结果通道、100001 个样本。试算与事件探测也计入 3000 万槽次的求值预算。超限拒绝，不截短结果。

### 量与单位

端口以有限实标量为主，单独跟踪布尔类型；固定宽度向量只供路由。矩阵和复数不能隐式进入实标量端口。可用 `Port::real("V")?.scalar_si(&value,"mV")?` 显式导入带单位的工作区数值。图内算术用相干 SI；源值、初值、上下限与显示值按声明单位。角度、角速度、频率、绝对温度和普通量分开检查。明确表示的 Hz 与 rad/s 不直接相连；`ruat convert 1 Hz rad/s` 才按 2π 换算。分类按解析后的因子，`Hz^1` 与 `rad*s^-1` 同样能识别。普通 `1/s` 不指定周期或角度，在转换中不会自动应用 2π。旧 ruat 1/2 的方程表达式和 trace 仍按七维量纲检查，不跟踪这种类别，不能借助重标记 trace 完成 Hz 到 rad/s 的换算。角速度可为负，设备表仍保留简单命名的无源元件与频率等正值约束。组合单位不能表达所有物理量类别，例如转矩和能量仍需用户核对。

degC/degF 是带偏移绝对温标，图内 K 用作线性量，温差可用 difference 求出；不能直接把两个摄氏度相加或让偏移量进入乘积。普通 SI 复合式沿用[基础层](FOUNDATION.md)语法。版本库同一设备的修订需保持字段、量纲及已识别类别；旧版设备记录和工程参数扫描允许 K 与 °C/°F 作为同类温标换算，不把这一例外应用到图端口。资料审核与运行结果无关：`db inspect` 的 review_evidence 为 provided、missing 或 not_reviewed；identity_verified=false，材料存在不代表身份、实测或适用性已核验。旧版 reviewed 行可读，不补造证据。图本身不从数据库自动选型或读取外部参数。

旧 CLI 保留错误文本和退出码。原生 `Model::checked`、`Graph::checked`、`Workspace::execute_checked` 返回 Diagnostic，保留 detail、可用时的 line 以及 E_FINITE / E_DUPLICATE / E_UNIT_TYPE / E_DIV_ZERO / E_INPUT 分类；不识别的细分情形归 E_INPUT。图的 G_PORT、G_DRIVER、G_MISSING、G_TYPE、G_LOOP 等细码在 detail 中。

## 模块表

下表的第一列接在 `block ID` 后，U 代表输出单位，I、A、B、G 代表输入或增益单位。除特别说明外，时间单位 s，数量值按 U，输入次序等于端口次序。

| 声明 | 输入与含义 |
|---|---|
| `constant U 值` | 常量，无输入 |
| `step U 时刻 前值 后值` | 时刻本身取后值 |
| `ramp U 斜率 初值` | 初值 + 斜率 × t，斜率单位 U/s |
| `sine U 幅值 Hz 相位 偏置` | 频率为正，相位 rad |
| `pulse U 宽度 周期 高值 低值` | 每个周期从高值开始，0 < 宽度 < 周期 |
| `random U 周期 种子 下界 上界` | 无符号 64 位十进制种子；按采样编号产生均匀伪随机值并保持，不用于保密 |
| `sum U +-+` | 每个符号对应一个 U 输入，1–16 路 |
| `difference K degC` | 两个绝对温度输入，输出第一个减第二个 |
| `gain U 系数 [G [I]]` | 1 路；省略 G 表示同类无单位增益。给出 G 时从 U/G 推导输入量纲，若输入有角速度等类别需显式写 I，如 `gain V 1 V*s/rad rad/s` |
| `product U A B`、`divide U A B` | 两路输入相乘或 A 除以 B，检查结果量纲与除零 |
| `abs U`、`power U I 指数` | 绝对值、−16 至 16 整数次幂；拒绝非有限结果 |
| `integrator U 初值` | U/s 输入；连续积分 |
| `derivative U τ` | 输入量纲 U·s；带滤波微分 s/(1+τs)，τ>0，滤波初值 0，不是理想微分 |
| `transfer U I 分子 分母` | 1 路连续有理传递函数，按 s 降幂逗号列表，无空格；分子阶数不高于分母，初态 0 |
| `state_space U I A B C D X0` | 单入单出，A 按行展开，其余向量用逗号分隔；x′=Ax+Bu，y=Cx+Du；系数按相干 SI |
| `delay U 周期 初值`、`hold U 周期` | 一拍延迟、零阶保持 |
| `discrete_integrator U 周期 初值` | 输入 U/s，前向矩形积分，下一拍输出 |
| `saturation U 下界 上界`、`dead_zone U 下界 上界` | 钳位、死区（输入减去钳位值） |
| `relay U 下阈 上阈 关值 开值` | 初始关，低于或等于下阈关，高于或等于上阈开；两阈间保持，按计划采样时刻判定 |
| `rate_limit U 周期 下降率 上升率 初值` | 斜率幅值均为正，单位 U/s，t=0 输出初值 |
| `compare 1 I lt\|le\|eq\|ne\|ge\|gt` | 两个 I 输入，输出布尔，eq 为精确比较 |
| `and 1`、`or 1`、`not 1` | 两路与、两路或、一路非。布尔不能隐式接实数 |
| `switch U` | 三路依次为布尔条件、真值、假值 |
| `mux U N`、`demux U N`、`selector U N i` | 2–16 路同类实数打包、拆分或按 0 基下标取一项 |
| `pid U I Kp Ki Kd τ 下限 上限` | 连续控制器；仅 P、PI、PD 时将不用的增益设零。增益按相干 SI，限幅按 U |
| `sampled_pid U 周期 I Kp Ki Kd τ 下限 上限` | 离散控制器；输出在采样时直通并保持 |
| `scope U`、`display U`、`log U` | 均记录一路，ID 是通道名。Rust 提供波形、JSON 提供末值、CSV 提供全轨迹。没有 GUI 示波器窗口 |

## 调度、求解和事件

1. 初始状态只在每次 run 开头建立。时钟从 0 起，以整数编号乘周期生成；先对齐邻近的基准网格和终点，再按 16 倍机器精度的相对尺度合并时刻。每个离散任务在自己的时刻最多更新一次。
2. 先同时曝光各触发延迟和离散积分器的上一拍缓存。按直接依赖计算保持器及其他输出；所有本拍写入依赖同一份已算输出，不能读另一模块刚写的下一拍值。未到期的模块继续保持。
3. 更新缓存后，连续求解的各个阶段、拒步、牛顿迭代和过零探测都只试算，不改时钟或随机序列。阶跃和脉冲的已知边界切开积分区间，末端导数取左极限，记录与下一步取右极限。没有连续状态时不做虚拟积分。
4. 对接受步端点检查状态是否按指定方向夹住阈值；显式法用带舍入补偿的状态比较，单纯接近阈值不触发。使用有界二分定位夹逼中的过零。BDF2 在两端点间线性插值；其他方法重算试步，RK45 若探测或截断步不满足嵌入误差要求则拒步重试。命中输出边界时合并；同刻按事件名排序，同一状态有冲突重置则报错。重置先于同刻采样，主波形只留重置后值，JSON 事件表另列前后值。初值恰等阈值不触发。只处理端点可见的过零，不能保证发现一步内穿越两次又返回、相切或任意隐式逻辑切换。必要时缩小 DT 或 RK45 的 MAX；这不是高阶稠密输出。

| solver 参数 | 适用与边界 |
|---|---|
| `euler`、`rk2`、`rk4` | 显式 Euler、中点、经典四阶。每个计划区间一步，遇事件切段 |
| `rk45 ABS REL MIN MAX` | Dormand–Prince 5(4)。每一分量用 ABS + REL × max(起点绝对值, 终点绝对值) 作尺度；以最大比值判定，超过 1 拒步。ABS>0、REL≥0，0<MIN≤MAX。允许为对齐边界短于 MIN；事件试步不满足自有误差要求时缩短原步重试，受 MIN 约束无法继续时报告错误 |
| `backward`、`bdf2` | 后向 Euler、变距二阶 BDF。启动、连续右端已知不连续变化、状态重置后或步长比超出 0.5–2 时用后向 Euler；与连续右端无关的时钟不清空历史。采用按状态尺度探测的数值雅可比、残差行缩放、带主元稠密求解，最多 12 次 Newton；残差为零或缩放后残差与估算修正均足够小才接受，失败报时间和步长 |
| `discrete` | 无连续状态；按离散时钟并集执行 |

`ode::solve` 支持显式 RHS 和独立输出时间轴。`ode::consistent` 检查给定初值残差，`ode::backward_residual` 可对 F(t,y,y′)=0 做单步后向 Euler；RC 测试锁定一致初值，错误电流被拒绝。尚无通用 DAE 降阶、MNA、变阶 BDF 或自动初值生成。旧 ruat 1/2 方程继续走原固定步 RK4，避免改变保存工程的结果。

## 控制分析

`control::Pid` 采用并联式，初始积分贡献 z 和滤波状态 q 均为 0。连续式 q′=(e−q)/τ，输出指令 Kp·e+z+Kd·q′；Kd 非零时 τ>0。z′=Ki·e，若积分方向会加重现有限幅则冻结；离散式用左矩形积分和分段常值误差下的一阶滤波零阶保持公式。短周期保留小增量，长周期保留可表示的衰减余量。

`control::Transfer` 支持 series 串联、feedback 负反馈 G/(1+GH)、frequency 复频响、bode（rad/s、dB、主值角度）、zeros、poles 和 stability。state_space 转成可控标准型，`StateSpace::step` 与 `impulse` 给出从 t=0 开始的响应。D≠0 的脉冲含 Dirac 项，拒绝用普通采样表示。系统仅支持实系数单输入单输出、阶数至多 16；不自动约消零极点，不输出渲染图。二次以内用解析根，高阶迭代并检查残差，极端系数或病态重根不能保证根坐标准确。稳定性独立用移位 Routh 判别：只有可靠地判出所有极点都在负裕量线左侧才返回 `Stable`，可靠地判出有极点在正裕量线右侧才返回 `Unstable`，其余（包括恰在边界或无法判定）返回 `Boundary`。串联和负反馈的内部系数乘积超出浮点范围时尝试按同一倍数缩放单个传递函数的分子和分母；无法保留系数则报错。Bode 精确零响应没有定义相位，`bode` 保留显式错误，不返回伪造的有限 dB 或相位。

执行 `cargo test --locked --offline --lib` 可复算上述单元测试：阶次、拒步、刚性衰减与奇异迭代、端点过零、事件并发、抗饱和、开闭环稳态误差、二阶峰值及 Bode 等。具体边界和程序见 [数值测试](../src/graph/numerics.rs) 与 [模块测试](../src/graph/tests.rs)。
