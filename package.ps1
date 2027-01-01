$ErrorActionPreference='Stop'
Set-Location $PSScriptRoot
$csc=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
& $csc /nologo /target:winexe /platform:x64 /optimize+ /win32icon:icons/icon.ico /resource:portable/LiteCodexGateway.exe,LiteCodexGateway.exe /resource:portable/WebView2Loader.dll,WebView2Loader.dll /out:LiteCodexGateway-Setup.exe Setup.cs
if($LASTEXITCODE){throw 'Installer build failed'}
Compress-Archive -Path portable/* -DestinationPath LiteCodexGateway-Portable.zip -Force
Compress-Archive -Path src,ui,icons,build.rs,Cargo.toml,Cargo.lock,templates.json,tauri.conf.json,Setup.cs,package.ps1,README.md,LICENSE,CHANGELOG.md,.gitignore -DestinationPath LiteCodexGateway-Source.zip -Force
