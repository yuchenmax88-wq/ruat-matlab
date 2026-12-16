# RUAT v0.8.0 演示

**离线科学计算与电路仿真，Rust 内核。** 本页展示 GitHub 公开的 [v0.8.0 源码基线](https://github.com/yuchenmax88-wq/rust-matlab/tree/9f23ee2b8f3d623609634414afc0e81d63ea0218)，不包含尚未发布的功能。

[下载单文件浏览器工作台](RUAT.html?raw=1) · [查看公开 RLC 算例](rlc.physics) · [v0.8.0 验收与支持范围](../V08-ACCEPTANCE.md)

## 1. 在浏览器运行脚本

下载 `RUAT.html` 后直接用浏览器打开，不需要账号、服务器或 MATLAB。可先运行工作台内的示例，再改一个参数重算、查看变量或绘图。下图是用公开版单文件工作台运行 RC 示例后的实拍，不是原生 Windows 工作台。

### RC 工程：时域仿真

![实际运行的 RC 工程：501 个样点，3 项工程检查通过](assets/workbench.jpg)

### RC 低通：幅频响应

![实际运行的 RC 幅频响应：101 个频率样点](assets/rc-frequency.jpg)

也可以从源代码自行生成该文件：

```sh
rustup target add wasm32-unknown-unknown
cargo run --locked --offline --example offline
```

然后打开 `target/RUAT.html`。

## 2. 复算串联 RLC

[下载 `rlc.physics`](rlc.physics?raw=1)，放到仓库根目录。此示例用 **5 V** 源、**4 Ω** 电阻、**10 mH** 电感和 **100 µF** 电容。公版使用文本声明节点和元件，由命令行求解，并不在浏览器画布上接线。

```sh
cargo build --locked --offline --release --bin ruat
./target/release/ruat physics rlc.physics rlc-output
```

`rlc-output` 必须尚不存在。Windows 上对应的程序是 `target\release\ruat.exe`。运行完会生成 `waveforms.csv`、`audit.csv` 和 `result.json`。此示例没有内嵌参考，终端显示 `unchecked`、进程退出码为 3 是预期行为：它不代表已经通过独立验收。

## 演示边界

v0.8.0 不提供 MATLAB / Simulink 文件交换或通用物理连线画布。这里展示的是公开版的浏览器工作台和有限范围的物理电路 CLI。参见 [v0.8.0 验收记录](../V08-ACCEPTANCE.md)及 [MIT 许可证](../../LICENSE)。
