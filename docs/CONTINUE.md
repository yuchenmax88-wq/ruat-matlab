# 换设备、换会话后继续 RUAT

**最短接续指令**　把仓库作为工作目录打开，向 Codex 发送下面这句话。

> 按 AGENTS.md 接续 RUAT。先核对远端开发分支、工作区改动和 docs/PROGRESS.md，再从第一个未完成项继续。按路线图验收，结束前更新进度，告诉我哪些内容已同步到 GitHub。

若只想查看进度，可说“只读核对当前版本、最近一次验收和下一步，暂不改代码”。需要上传时，加上“把这次工作和进度一起推送到开发分支并核对提交”。

## 1. 找到当前开发分支

新设备需要 Git、该私有仓库的访问权限，以及能编译 Rust 2024 edition 的稳定工具链和本机链接器。已有克隆可跳过这两行。

```sh
git clone https://github.com/yuchenmax88-wq/rust-matlab.git
cd rust-matlab
```

在仓库根目录执行。默认分支的入口能帮助旧设备发现已经切换的开发分支。

```sh
git status -sb
git fetch origin
git show origin/main:docs/PROGRESS.md
git branch -avv
```

V0.4 交接请以 `origin/v0.4` 的进度为准。默认分支入口可能仍指向旧版；先核对远端分支，避免在主分支上进行研发。如后续已有明确交接，改用最新指定分支。新克隆只有一个同名远端分支时，`git switch` 会自动建立本地跟踪分支。有未提交工作或分支已分叉时，先保留并核对本地修改，不要强制切换。

```sh
git switch v0.4
git pull --ff-only origin v0.4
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

离线页面或共享计算接口有改动时，另装 WebAssembly 目标和 Node.js，执行以下验证。首次下载工具链组件需要网络。生成的 `target/RUAT.html` 可以直接在浏览器中打开。

```sh
rustup target add wasm32-unknown-unknown
cargo run --offline --locked --example offline
node validation/offline.mjs
```

## 3. 结束会话或换机前

1. 对照[协作约定](../AGENTS.md)更新开发分支进度页。标明已验证、进行中、阻塞和第一个可执行动作。任务变更原因和测试证据跟代码一起保留。
2. 查看 `git status -sb`、`git diff` 和 `git diff --cached`。只暂存相关文件，排除本机路径、私人数据和构建产物。注意工程及工作区可能包含脚本历史。
3. 获得上传授权后，提交并推送代码及进度。以当前跟踪分支为例，执行 `git fetch origin` 后比较 `git rev-parse HEAD` 与 `git rev-parse '@{upstream}'`，并用 `git status -sb` 确认未同步改动。换分支时还要检查默认分支的进度入口。
4. 在交接回复中写出分支、提交、测试结论和剩余工作。没有联网或未获上传授权时说明本地状态，避免另一台设备误以为已经同步。

项目将可复用的决定和测试证据保存在 Git 中。手工编辑、未遵循 AGENTS.md 的工具和仅存在于聊天中的新决定，仍需在交接时写入仓库。
