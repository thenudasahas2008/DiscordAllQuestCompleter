$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

$csc = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
$wpfDir = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319\WPF"
$fxDir = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319"

& $csc `
  /nologo `
  /target:winexe `
  /platform:x64 `
  /optimize+ `
  /out:"DiscordQuestStudio.exe" `
  /resource:"src\payload.js,payload.js" `
  /r:"$wpfDir\PresentationCore.dll" `
  /r:"$wpfDir\PresentationFramework.dll" `
  /r:"$wpfDir\WindowsBase.dll" `
  /r:"$fxDir\System.Xaml.dll" `
  /r:"$fxDir\System.Net.Http.dll" `
  /r:"$fxDir\System.Web.Extensions.dll" `
  /r:"$fxDir\System.Management.dll" `
  native\Models.cs `
  native\DiscordLauncher.cs `
  native\CdpClient.cs `
  native\MainWindow.cs `
  native\Program.cs

if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Output "Built DiscordQuestStudio.exe successfully!"
