# Windows x64 · RUAT 离线便携说明

成品是普通 ZIP，不安装组件、不包含 .NET Runtime 或用户设置，也不是安装器或签名包。已兼容环境需 Windows x64 与 .NET Framework 4.8+。压缩包严格包含五件：`RUAT.Workbench.exe`、`ruat.exe`、`LICENSE.txt`、`README.txt`、`SHA256SUMS.txt`。先完整解压到新目录，从那里打开 Workbench，保留同目录 CLI。清单验的是已知字节，不是数字签名。

## v0.9.0 发布构建

使用[固定工具链的发布构建流程](V09-WINDOWS-REPRODUCIBLE-BUILD.md)和 `-ReleaseCompilerPackage`。下文的系统自带 C# 编译器只用于开发预览，生成的程序不能作为可复现发布物。

## 从源码重做（开发预览）

在发布源码根目录用 PowerShell 7.2+、已安装的 Rust 工具链与 Windows x64 .NET Framework 内置 C# 编译器执行。以下目录均应为新目录，使用已存在的本机临时父目录；脚本不联网安装依赖。正式 QA 可以把完整来源复制到另一新目录进行（逐件核公开清单），以免 `examples/quality` 的默认 `target` 写入归档源码。

```powershell
$dest = Join-Path $env:TEMP 'r05-example'
./desktop/build.ps1 -OutputDirectory (Join-Path $dest 'app') -TargetDirectory (Join-Path $dest 'cargo')
./desktop/fingerprint-portable-source.ps1 -OutputFile (Join-Path $dest 'build-inputs.sha256')
./desktop/package-portable.ps1 -AppDirectory (Join-Path $dest 'app') -OutputFile (Join-Path $dest 'RUAT-Windows-x64.zip')
./desktop/verify-portable.ps1 -PackagePath (Join-Path $dest 'RUAT-Windows-x64.zip') -ExtractDirectory (Join-Path $dest 'extract') -RunNativeTests
```

`-RunNativeTests` 使用独立短临时目录、隔离恢复与界面配置，从**解包版**跑布局、数据库、源码工具、变量/矩阵、诊断、标签、恢复、模型库、调试、外观、源码历史及 Gain 属性 12 套门禁。跨进程的单工程验收是**独立命令**，不属于上述 12 套。不应使用历史预览的结果或未配对的 CLI：

```powershell
$app = Join-Path $dest 'extract'
$appSha = (Get-FileHash (Join-Path $app 'RUAT.Workbench.exe') -Algorithm SHA256).Hash
$cliSha = (Get-FileHash (Join-Path $app 'ruat.exe') -Algorithm SHA256).Hash
./desktop/test-workbench-v05-loop.ps1 -AppDirectory $app -AppSha256 $appSha -CliSha256 $cliSha
./desktop/test-script.ps1 -AppDirectory $app -AppSha256 $appSha -CliSha256 $cliSha
```

验收包含编辑、F7 检查、F6 标量、撤销/重做、另存、独立进程重开和同包 CLI 逐点复算。内置例没有独立参考时，CLI 退出码 3 是“未验证”，不是“验证通过”；上面的专项脚本另外使用解析值核对完整轨迹。

对固定的一组程序文件，打包器使用固定成员顺序、相同时间戳和新名写入；可以复做两份 ZIP 并比较 SHA-256。独立编译的 Rust/C# 文件是否逐字节一致是另一个问题，不能由包装结果推出。源清单从明列的 Rust 公共文件、实际 C# 编译清单和九份嵌入工程生成，不需要 Git，现场工程或真实恢复副本不在清单内。

V0.7 的画布、Scope、子系统和保留的科学绘图门禁见 [V0.7 验收](V07-ACCEPTANCE.md)。下面保留复现方法；V0.7 的此次本地验收未新增整包启动计量，不将旧版数据移用为本版实测。

## 启动与空闲数据

正式测量使用从同一便携 ZIP 解出的真实空白工作台。和交付的一样，它绑定 `RUAT.Workbench.exe` 与同目录 `ruat.exe`，不是另一份测试二进制。关掉同机其它 RUAT 实例，等待编译和验收退出后串行采样：

```powershell
$zip = Join-Path $dest 'RUAT-Windows-x64.zip'
$zipSha = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash
./desktop/measure-app-start.ps1 -PackagePath $zip -ExpectedZipSha256 $zipSha -Pairs 8
```

每对在新的解包路径先运行一次，再在同路径启动一个全新进程；每进程使用隔离的空白默认设置，不篡改真实偏好。实际 WinForms 窗体在不抢焦点的测量模式下运行；父进程接收并报告 `Shown` 和 `Ready` 确认的单调时间，含进程调度和管道开销，不计实际屏幕首帧。`Ready` 后约 0.25–2.25 秒以 100 ms 步长测 21 次本进程工作集及私有内存；分别报告两组的中位数、P95 和范围，并保留样本。记录包体大小和 ZIP/EXE 哈希。没有清系统缓存或重启，OS、磁盘、CLR 和扫描器缓存未知，解包校验本身也会读文件；这不是系统冷启动、工程加载、外部子进程、实屏交互或其他机器的性能。原 `desktop/measure-portable.ps1` 是不同的单点诊断，不用于这项正式统计。

## 独立轻量入口

本发布源码原有的 `ui/bridge.rs` 与 `ui/workbench.html` 可经 `cargo run --locked --offline --example offline` 在验证副本生成单文件 `target/RUAT.html`，随后运行 `node validation/offline.mjs` 验证。它无需安装服务器，与 Windows 原生 ZIP 一起保留为独立的轻量应用，不是后续图形画布。
