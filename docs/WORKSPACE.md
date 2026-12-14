# 数学工作区 · 0.3

## 从拟合到 RC 仿真

五组电压电流均为合成读数。拟合模型约束截距为零，求解 I × R ≈ V 的最小二乘解。I 是安培列向量，V 是伏特列向量。示例中读数对理想值的偏差与 I 正交，所以 Rfit 为 1000 Ω，电压残差均方根约 8.944 mV。

在工程根目录运行，输出目录名需要尚未使用。

```sh
cargo run --locked --offline --release -- calc examples/fit.m fit-results
cargo run --locked --offline --release -- run data/catalog.tsv projects/rc.ruat fitted-rc --bind examples/fit.m R1k Rfit
```

第一条导出所有变量。第二条执行同一脚本，将标量 Rfit 以条目 R1k 的单位写入本次运行的内存副本，接着求解 RC 模型。参数表文件保持不变，结果来源标为 workspace/Rfit。工作区只有实数，无法自动推断输入单位，用户须保证标量采用目标条目对应的 SI 单位。模型内仍执行量纲检查。

## 三种入口

- 命令行交互用 `cargo run --offline -- repl`。逐行输入脚本，分号抑制回显，未赋名的结果保存在 ans。用 :vars 查看变量，:history 查看本次会话成功执行的命令，:clear 清空变量和历史，:quit 退出。历史上限 100 条及 256 KiB。某行计算失败会回滚该行内的所有赋值。
- 批处理用 `ruat calc SCRIPT.m [NEW_OUTPUT_DIR [INPUT.csv]]`。指定无表头数值 CSV 时，脚本可用 data(:,1) 访问第一列。每次都新建工作区。成功时退出码 0，标准输出 JSON 的 status 为 computed，只表示完成了计算。失败时退出码 2，status 为 error。若给了输出目录，会为每个变量生成 CSV，索引前缀防止 Windows 大小写文件名冲突。workspace.json 中的 data 按行存储，脚本中的线性索引按列计算。
- 离线工作区由 Rust 内核编译到 WebAssembly，HTML、CSS 和 JavaScript 负责交互及绘图。运行下面两条命令后在浏览器打开 target/RUAT.html。首次安装目标平台需要可用的 Rust 下载源。生成后可离线复制使用，不依赖后台服务。也可在单独的设备上打开文件。

```sh
rustup target add wasm32-unknown-unknown
cargo run --offline --locked --example offline
```

打开离线页面时默认展示带参数快照的 RC 工程。用“打开工程 / 工作区”读取 .ruat 工程或 .ruws 文件。在本地文件页签，每次运行从原文件保存的变量重新开始，不会回放历史。另存可得到包含更新后工作区的工程副本，模型绑定保持不变。浏览器波形导出限制为所有通道合计 25 万个数据点，更大的模型请用命令行。参阅[工程与扫描](PROJECT.md)。

每次点击运行都从头计算当前页签。切换示例保留草稿，刷新网页会清空未导出的修改。普通脚本示例和 CSV 页签有名为 Rfit 的变量时默认绑定 5 V、1 μF 的 RC 模型。0.3.9 起页面另有 RC 频响（`H` 复数、幅值/相位曲线）与稀疏方程（`spmv`/`cg`）两个示例；含复数的变量可分开导出实部与虚部，快照使用 `ruat-workspace 2`。修改拟合值会使固定的基准点偏离，不能据此判定新参数错误。变量名、CSV、JSON 和波形均可单独查看或导出。CSV 页签可以用下面的脚本处理两列电流、电压读数。

```matlab
I = data(:,1);
V = data(:,2);
Rfit = I \ V;
predicted = I * Rfit;
residual = V - predicted;
```

## 已实现的 MATLAB 语法子集

| 功能 | 范围 |
|---|---|
| 赋值与注释 | 每条语句写在同一行，以分号或换行分隔，百分号引入行注释 |
| 矩阵 | 非空、有限 f64。方括号内只接受数值字面量，空格或逗号分列，分号分行 |
| 索引 | 从 1 起算，支持 A(i)、A(i,j)、A(:)、A(:,j)、A(i,:) |
| 运算 | 加减、矩阵乘法、左除、标量右除、点乘、点除、逐元素幂、实数转置。矩阵幂要求方阵及绝对值至多 1024 的整数指数 |
| 函数 | sin、cos、exp、log、sqrt、abs、sum、mean、size、numel、transpose、inv、向量 norm、ones、zeros、eye、三参数 linspace、常量 pi |
| 左除 | 方阵采用部分选主元的高斯消元。高矩阵采用 Householder QR，支持多个右端项。欠定、秩亏或过小主元显式报错。阈值为 16 × 行数 × f64 机器精度，作用于按最大绝对元素归一化的系数矩阵。该阈值是诊断规则，不能替代条件数估计 |

脚本和仿真模型有各自的解析器。两者共享数值扫描和基础运算优先级。脚本支持实数与复数矩阵（`complex`、`real`、`imag`、`abs`、`angle`、共轭转置 `'`）及三列坐标的 `spmv`/`cg`，但仍不支持通用稀疏变量、一般广播、任意函数、循环、图形命令或完整 .m 工程。CSV 输入仅接受无表头、无引号、无空值的矩形数值表。单个矩阵最多 10 万个元素，工作区合计最多 20 万个 f64 分量（复数占两个）和 128 个变量。每次脚本最多 128 KiB、512 个语句，单条 8192 个 ASCII 字节。求解与乘法受工作量限制。较大的计算会占用浏览器主线程。
