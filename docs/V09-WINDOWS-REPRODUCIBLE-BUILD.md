# Windows x64 release build

Runtime requirements are unchanged: Windows x64 and .NET Framework 4.8+.
Release builders additionally need PowerShell 7.2+, the native x86_64-pc-windows-gnu Rust and Cargo 1.100.1 toolchain, and the original [Microsoft.Net.Compilers.Toolset 4.14.0](https://www.nuget.org/packages/Microsoft.Net.Compilers.Toolset/4.14.0) package file. Install nothing as part of this offline script; make the verified Rust toolchain available on the build process PATH.

Run the release build from a fresh copy of the pinned sources, with a fresh Cargo home, target and temporary path. Keep the same absolute working paths when rebuilding from scratch. Pass the unmodified NuGet package to the build script:

```powershell
./desktop/build.ps1 -OutputDirectory $freshApp -TargetDirectory $freshTarget -ReleaseCompilerPackage $pinnedNugetFile
./desktop/package-portable.ps1 -AppDirectory $freshApp -OutputFile $newZip
```

The script checks the NuGet package digest and signed compiler publisher, enables C# deterministic output, maps local paths, and suppresses generated PE timestamps in the native GNU linker. Do not normalize the resulting files after building. Independently recreate the working directories, rebuild, and compare the original SHA-256 of both EXEs and the complete ZIP. Repacking a single build is a separate check, not proof of reproducible compilation. Without `-ReleaseCompilerPackage`, the Framework compiler remains the local development fallback and must not be used for a reproducible release.
