# 同类 Rust 科学计算项目参考

核对日期：2026-12-16。根据上游仓库和公开文档记录其自述与可见结构；本轮未构建、运行或独立测量这些项目。三方代码、样例、夹具、图像和测试结果不并入 RUAT。

| 项目 | 可核对的做法 | RUAT 的取舍 |
| --- | --- | --- |
| [PhTirst/OpenMat](https://github.com/PhTirst/OpenMat/tree/6e843eb0fa8f8c5436b23d241952bcef8a491dde) | 把 MATLAB R2022b 基础语言作为兼容目标，以规格和独立的 [conformance 测试](https://github.com/PhTirst/OpenMat/blob/6e843eb0fa8f8c5436b23d241952bcef8a491dde/tests/conformance/README.md) 定义已支持的行为；其公开 CI 不运行 MATLAB。 | 每个兼容断言都带目标版本、类型、形状、值和诊断。普通 CI 离线复跑自有夹具；外部 MATLAB 参考单独记录版本、来源和执行条件。不要把冻结对照版本写成已完成全部兼容。 |
| [RunMat](https://github.com/runmat-org/runmat/tree/ba6e847eba0940c74b7fd89e03b849def997c596) | [兼容说明](https://runmat.com/docs/runtime/matlab-compatibility)区分 MATLAB 模式和原生扩展；[GPU 文档](https://runmat.com/docs/runtime/gpu)以 CPU 为语义基准，按上传、调度、同步、回传等总成本决定加速，合并合适的数组运算。 | RUAT 先把两个前端共用的带类型 IR 和 CPU 参考执行做扎实。测冷启、数据移动、临时分配和峰值内存，再开加速后端；不能用只计 GPU 核心耗时的结果宣称整段更快。 |
| [MatRust-Studio](https://github.com/varunkumar898/MatRust-Studio/tree/9cdefa46fb0bfc1aa292f465a011123dea5c066b) | README 把容器检查、组件树、回调执行和渲染拆开，提供 App Designer 独立分析与可选 MATLAB 委托；README 同时注明仓库 App 测试素材是合成的，不能据此宣称真实应用覆盖。 | 先定义 UI 树、数据绑定、回调事件和桌面引擎协议，再接多平台外壳；把真实 App 的检查、打开、回调执行、保存与重开分开验收。RUAT 的常规执行不回退到 MATLAB；它只作为隔离的外部对照。 |

OpenMat 与同名 `dhve/OpenMat` 不是同一仓库；此处 MatRust-Studio 也特指 `varunkumar898/MatRust-Studio`。不以 star、项目自报测试数量或宣传基准判断兼容度。本轮依据上游设计提炼 RUAT 自己的测试与接口，不引第三方依赖，不改许可证。

## 可执行的第一步：原生 Value/IR 切片

**顺序**：正在写的受控源＋二极管共用方程先按原门槛验收，不因调研切换主线；随后做一个从脚本输入到诊断与计算结果的最小真实链路，而不是单独加若干空类型。原生和 MATLAB 前端的索引规则可以明示不同，但执行层共享类型、形状、数值和错误协议。暂不引入 JIT、GPU、新 GUI 或对外的全语言声明。

先封存以下 RUAT 自写测试输入。这里是根据[MathWorks 索引规则](https://www.mathworks.com/help/matlab/math/array-indexing.html)和[矩阵运算说明](https://www.mathworks.com/help/matlab/math/matrices-in-the-matlab-environment.html)拟定的预期，不是已在 MATLAB 或新 RUAT 候选运行的结果。

| 编号 | 预期语义 |
| --- | --- |
| A1 | `A=[1 3; 2 4]; A(:)` 返回 `[1;2;3;4]`，结果是 `4×1` 的 double；检查逻辑顺序，不预先承诺底层存储布局。 |
| A2 | 同一 A 的 `A(:,end)` 为 `[3;4]`，并保持 `2×1`。 |
| A3 | `A+[10 20]` 为 `[11 23;12 24]`；`A+[10;20;30]` 必须明确拒绝，不截断或补造数据。 |
| A4 | `A([true,false;false,true])` 为列向量 `[1;4]`；同时记录逻辑值与数值索引的区别。 |
| A5 | `z=[1+2i,3-4i]` 的共轭转置 `z'` 为 `[1-2i;3+4i]`，普通转置 `z.'` 为 `[1+2i;3-4i]`，都应保持列向量。 |
| A6 | `A(0)` 拒绝；诊断指出原表达式，失败不得提交半成品工作区状态。 |

每例记录语言模式、目标版本、输入、输出形状/类型/值以及诊断类别；拿到可授权的真实外部运行证据后才确认对照。首轮逐项说明哪些输入能从用户入口跑通，哪些仍是明确待办。CLI 先通过，再用同一契约对照离线 WASM，避免为了第二个入口复制解释器。

## 两条后续实验

- **性能**：固定表达式、数组尺寸和数值精度，对比 CPU 参考结果、分配、峰值内存、端到端耗时；缩小用例与千万元素级分开，GPU 必须计入传输和同步。第三方只能作为同机外部比对，不把厂商报告当成 RUAT 实测。
- **桌面**：先让一个「按钮 → Rust 回调 → 更新图形和工作区 → 保存/搬移/重开」真实小应用通过，与一份合法授权的真实 App 外部对照分开登记。优先保持现有 WinForms 稳定，待协议可重跑后接跨平台前端。
