# RUAT 0.3 工程、工作区和本地数据库

## 从一份工程开始

以下 PowerShell 命令在仓库根目录运行。先构建一次，随后可直接使用可执行文件。命令创建的结果目录和文件都需要新名称，以免覆盖已有结果。

```powershell
cargo build --offline --locked --release
$ruat = '.\target\release\ruat.exe'
& $ruat project projects/filter.ruat rc-results
& $ruat resume projects/filter.ruat
& $ruat grid projects/filter.ruat 'Stage.R:ohm=@resistances' 'Stage.C:F=@capacitances'
```

打开 `rc-results/report.html` 查看基准波形。目录内另有 `waveforms.csv` 和 `result.json`。命令行以 JSON 输出结果，便于外部程序读取。

| 命令 | 退出码及含义 |
|---|---|
| project、run | 0 参考点通过，1 参考点偏离，3 没有参考点 |
| grid、sweep | 0 表示扫描结束，数值仍为 unchecked |
| calc、resume、pack、db | 0 表示操作成功 |
| 所有命令 | 2 表示输入、求解或文件错误，查看 message |

## 分别维护方程、型号和验收数据

[模型库](../models/)里的模板包含方程、步长和输出通道。以 RC 为例，`use R Stage.R` 把设备槽 Stage 的 R 字段绑定到方程变量 R。一个设备的多个字段共用版本号和审核记录。供电标量由 Supply 单独绑定。旧版四列参数表和 `run` 命令仍可使用。

```powershell
& $ruat calc examples/axes.m axes-output
& $ruat pack data/engineering.tsv models/rc.ruat my-filter.ruat Supply=V5@1 Stage=Filter@1 --checks validation/rc.checks --workspace axes-output/workspace.ruws
& $ruat project my-filter.ruat
& $ruat pack data/engineering.tsv models/rc.ruat other.ruat Supply=V5@1 Stage=Filter@2
& $ruat project other.ruat
```

Filter@2 的电阻为 2000 Ω。第二个工程没有指定参考值，预期返回 3。为新型号准备对应的 `.checks` 文件后再验收。该选项只接受非空的 check 语句集合、空行和 # 注释，追加到模型原有检查之后。模型、时间步长或工况改变后应重新确认参考值。

## 批量补充和审核

外部 AI 或数据维护者可以按 [candidates.tsv](../examples/candidates.tsv) 格式准备候选行。演示数据全部为合成值。[decisions.tsv](../examples/decisions.tsv) 仅用于演示审核流程。真实项目应先核对来源、适用工况、单位和独立参考数据，使用自己的审核人及依据。

```powershell
& $ruat db import data/engineering.tsv examples/candidates.tsv pending.tsv
& $ruat db inspect pending.tsv TrialRC@1
& $ruat db review pending.tsv examples/decisions.tsv audited.tsv
& $ruat db inspect audited.tsv
```

- import 只接收 pending 记录，拒绝重复键、单位变化和无效字段。任何一行验证失败，整批不写出。原表始终保留。
- review 的表头依次为 `record`、`decision`、`reviewer`、`evidence`。每个待审版本只允许一次决定。reviewed 允许使用，rejected 保留记录并禁止打包。修订需使用新版本号。
- demo 和 pending 也能打包用于试算。读取仿真 JSON 时请同时查看 `parameters` 中的 record、review、source、conditions 和可选的 reviewer、evidence。顶层 pass 只表示模型参考点符合容差。
- 审核信息由维护者声明。工具不鉴别审核人身份或判断资料真伪。文本可编辑，无防篡改签名。程序不连接外部 AI 服务。

### 数据库格式

[engineering.tsv](../data/engineering.tsv) 采用 UTF-8 制表符文本，文件最多 4 MiB，单行最多 1024 字节。按精确的 ID@版本建立内存索引。

| 列 | 范围 |
|---|---|
| id | ASCII 字母开头，后续允许字母、数字、下划线，共 1 至 48 字符 |
| revision | 无前导零的正整数，最大 4294967295 |
| value | 有限实数或设备字段列表 |
| unit | 1、s、V、A、ohm、F、H、W、Hz 或 device |
| review | demo、pending、reviewed、rejected |
| source、conditions | 来源和适用条件均必填，不能含控制字符 |
| reviewer、evidence | 扩展表头的最后两列，成对填写。旧七列表没有审核人信息 |

设备行的 unit 为 device，value 示例如 `R=1000:ohm;C=1e-6:F`。每行最多 32 个唯一字段。电阻、电容、电感、时间和频率必须为正。同一 ID 的各版本须保持字段集合与单位一致，变化时请另取 ID。

## 保存和恢复工作区

`calc` 在结果目录写入 workspace.ruws、workspace.json 和各变量的 CSV。可用 `ruat resume FILE [SCRIPT [NEW_DIR]]` 打开 .ruws 或附带工作区的工程。省略后续脚本时只查看变量，提供脚本时在已恢复的数据上继续计算。仅执行用户显式提供的新脚本。工作区不推断物理单位。

离线页面中的“保存工作区”只保存变量和历史，“另存工程”同时保留模型与锁定数据。再次运行脚本从打开时的快照开始。**文件包含命令历史，分享前请检查其中的数据。**

- 工程格式 `ruat 2` 的文件上限为 8 MiB。首行后为至多 128 个 `SLOT=ID@REV` 绑定，每个槽只绑定一次。随后是 [database] 选中记录、可选的 [workspace] 和 [model] 完整 ruat 1 模型（含检查最多 128 KiB）。重开时不查询外部文件。
- 工作区格式 `ruat-workspace 1` 的上限为 6 MiB，支持标量、向量和实矩阵。var 行依次保存名称、行数、列数、按行排列的逗号分隔数值，字段间用制表符分隔。history 行将反斜杠、回车和换行转义。支持 LF 和 CRLF。详细限制见[工作区](WORKSPACE.md)。
- 工作区脚本不覆盖已锁定参数。工程保存的是重算所需数据，不含图形布局和既往波形。

## 参数扫描

```powershell
& $ruat sweep projects/rc-locked.ruat R1k ohm examples/resistance.csv
& $ruat grid projects/filter.ruat 'Stage.R:ohm=examples/resistance.csv' 'Stage.C:F=@capacitances'
```

grid 接受 1 至 8 个参数轴，数据来自无表头 CSV（最多 8192 字节）或工作区变量。每轴 1 至 64 个值，须为单行或单列，单位与模型槽匹配。组合上限为 4096，且受总计算量限制。输入顺序与 axes 一致，最右侧变化最快。每组从相同初值开始，输出 inputs 和各通道 final 末值。扫描只编译一次模型，复用状态缓冲区，不保存逐组全波形。

RC 算例在 5 ms 时的解析值为 Vc = 5 × (1 − exp(−0.005 / (R × C)))。内置工程使用 500、1000、2000 Ω 与 1、2 μF 的六种组合。基准检查只适用于选定工况，扫描不会沿用其通过状态。
