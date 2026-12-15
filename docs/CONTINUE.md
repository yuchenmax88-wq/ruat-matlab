# 换设备、换会话后继续 RUAT

**最短接续指令**　把仓库作为工作目录打开，向 Codex 发送下面这句话。

> 按 AGENTS.md 接续 RUAT。先核对远端 main、工作区改动和 docs/PROGRESS.md，再从第一个未完成项继续。按路线图验收，结束前更新进度，告诉我哪些内容已同步到 GitHub。

若只想查看进度，可说“只读核对当前版本、最近一次验收和下一步，暂不改代码”。需要上传时，加上“把这次已验证的工作和进度一起同步到 main 并核对提交”。

## 1. 核对当前主线

新设备需要 Git、能编译 Rust 2024 edition 的稳定工具链和本机链接器。已有克隆可跳过这两行。

```sh
git clone https://github.com/yuchenmax88-wq/rust-matlab.git
cd rust-matlab
```

在仓库根目录执行，先确认本机改动和远端分支：

```sh
git status -sb
git branch -avv
git log -5 --oneline
git fetch origin
git ls-remote --heads origin
git show origin/main:docs/PROGRESS.md
```

`085eb95` 是 V0.4.5 的历史交接点，不是当前基线。V0.4.6 的历史提交是 [`f1076c1`](https://github.com/yuchenmax88-wq/rust-matlab/commit/f1076c13392e231f8994b0c5c5332270a51e9c4e)；不要从旧设备的本地同名分支继续。当前工作请核对实际读到的 `origin/main`、本机差异及[进度页](PROGRESS.md)。若联网命令失败，可查看本地代码和历史证据，但不要把缓存的 `origin/main` 当作实时远端状态。存在未提交修改、本地独有提交或分叉时，先保留并核对，不强制切换或覆盖。

只在确认本地改动已处理、且目标确为 `main` 时更新：

```sh
git switch main
git merge --ff-only origin/main
git status -sb
git log -5 --oneline
```

打开当前分支的[进度页](PROGRESS.md)与[路线图](ROADMAP.md)。若工作目录已有本地提交，用 `git log --oneline @{upstream}..HEAD` 检查；在 PowerShell 中请将范围写成 `'@{upstream}..HEAD'`。不同设备之间以已推送的提交为准，本机未提交或尚未推送的工作不会出现在新设备上。

## 2. 验证开发环境

如果 PowerShell 找不到 Cargo，先检查本机是否已为 RUAT 单独安装工具链。下面的设置仅在当前终端生效，不更改系统 PATH。若该目录不存在，请使用本机安装的 Rust stable 和对应链接器。

```powershell
$dev = Join-Path $env:LOCALAPPDATA 'ruat-dev'
if (Test-Path (Join-Path $dev 'cargo\bin\cargo.exe')) {
    $env:RUSTUP_HOME = Join-Path $dev 'rustup'
    $env:CARGO_HOME = Join-Path $dev 'cargo'
    $env:Path = (Join-Path $env:CARGO_HOME 'bin') + ';' + $env:Path
}
```

```sh
rustc --version
cargo --version
cargo test --locked --offline
cargo run --locked --offline --example acceptance
cargo run --locked --offline --release -- project projects/filter.ruat
```

最后一条适用于 v0.3 及以上。基准 RC 工程应输出 `status=pass`，501 个采样点，3 个检查通过，5 ms 时约 4.96631 V。若找不到 `projects/filter.ruat`，先核对当前分支。早期 v0.2 的验证入口是 `cargo run --locked --offline --release -- run data/catalog.tsv projects/rc.ruat`。

Rust 代码变更后检查格式、静态分析、回归测试和发布构建。首次使用 rustup 时可通过 `rustup component add rustfmt clippy` 安装检查工具。

```sh
cargo fmt --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline
cargo build --locked --offline --release
```

共享计算接口或离线页面改动时，安装 WebAssembly 编译目标和 Node.js，再运行完整门禁 `cargo run --locked --offline --example quality -- --full`。首次下载工具链组件需要网络。也可用下列命令单独复查离线页面；生成的 `target/RUAT.html` 可以直接在浏览器中打开。

```sh
rustup target add wasm32-unknown-unknown
cargo run --offline --locked --example offline
node validation/offline.mjs
```

V0.6.0 的工作台与数据验收见 [V0.6 验收](V06-ACCEPTANCE.md)。复核已验 Windows ZIP 时，解包到新目录，再把原生、科学二维与科学三维脚本指向同一对 `RUAT.Workbench.exe` 和 `ruat.exe`。独立 `RUAT-0.6.0.html` 不在 ZIP 内；不要用历史预览代替任一工件，或把旧版本 CI 当成本版本证据。当前 V0.7 的同包画布、实时示波和一级子系统验收见 [V0.7 验收](V07-ACCEPTANCE.md)。旧 HTML 和原生画布仍为不同入口。接续 V0.8 时，按[进度页](PROGRESS.md)单独制定拓扑物理范围。

## 3. 结束会话或换机前

1. 对照[协作约定](../AGENTS.md)更新开发分支进度页。标明已验证、进行中、阻塞和第一个可执行动作。任务变更原因和测试证据跟代码一起保留。
2. 查看 `git status -sb`、`git diff` 和 `git diff --cached`。只暂存相关文件，排除本机路径、私人数据和构建产物。注意工程及工作区可能包含脚本历史。
3. 获得上传授权后，提交并推送代码及进度。以当前跟踪分支为例，执行 `git fetch origin` 后比较 `git rev-parse HEAD` 与 `git rev-parse '@{upstream}'`，并用 `git status -sb` 确认未同步改动。换分支时还要检查默认分支的进度入口。
4. 在交接回复中写出分支、提交、测试结论和剩余工作。没有联网或未获上传授权时说明本地状态，避免另一台设备误以为已经同步。

验收记录至少包含版本、精确提交（未提交则写出基线及本地改动范围）、环境和工具链、实跑命令及退出码、测试数量、独立参考的版本与误差、已知限制。远端 CI 如有结果，应写明对应提交、运行链接和平台；本地 release 构建不等于发布安装包。未执行的路径、未验证的平台和独立算例的适用范围单列。

项目将可复用的决定和测试证据保存在 Git 中。手工编辑、未遵循 AGENTS.md 的工具和仅存在于聊天中的新决定，仍需在交接时写入仓库。
