param(
    [Parameter(Mandatory)]
    [string]$Nsis
)

$ErrorActionPreference = 'Stop'

# Use a small payload so the installer test is independent of GPU availability.
$sandbox = Join-Path $env:RUNNER_TEMP 'OpenWhispr installer test'
$installed = Join-Path $sandbox 'Installed App'
$source = Join-Path $sandbox 'launch.rs'
$payload = Join-Path $sandbox 'payload.exe'
$setup = Join-Path $sandbox 'setup.exe'
$started = Join-Path $installed 'started.txt'
$programs = [Environment]::GetFolderPath([Environment+SpecialFolder]::Programs)
$link = Join-Path $programs 'OpenWhispr\OpenWhispr.lnk'
[void](New-Item -ItemType Directory $sandbox -Force)

@'
fn main() {
    let executable = std::env::current_exe().unwrap();
    let directory = executable.parent().unwrap();
    if std::env::args_os().any(|arg| arg == "--show-settings")
        && std::env::current_dir().unwrap() == directory {
        std::fs::write(directory.join("started.txt"), "ok").unwrap();
    }
}
'@ | Set-Content -LiteralPath $source -Encoding utf8
& rustc --crate-name openwhispr_install_fixture -o $payload $source
if ($LASTEXITCODE -ne 0) { throw "Không biên dịch được chương trình kiểm thử." }

& $Nsis "/DEXE=$payload" "/DOUTPUT=$setup" "$PSScriptRoot\windows.nsi"
if ($LASTEXITCODE -ne 0) { throw "Không tạo được bộ cài kiểm thử." }

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class InstallerWindow
{
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr dialog, int id);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr wParam, StringBuilder text);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    delegate bool ChildWindow(IntPtr window, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr window, ChildWindow callback, IntPtr param);

    public static bool HasLabel(IntPtr window, string label)
    {
        bool found = false;
        EnumChildWindows(window, (child, param) =>
        {
            var text = new StringBuilder(128);
            SendMessage(child, 0x000D, (IntPtr)128, text);
            found = text.ToString().Normalize().Replace("&", "") == label;
            return !found;
        }, IntPtr.Zero);
        return found;
    }
}
'@

function Click-InstallerButton($Process, [string]$Label, [string]$ExpectedLabel) {
    $limit = [DateTime]::UtcNow.AddSeconds(30)
    do {
        $Process.Refresh()
        if ($Process.HasExited) { throw "Bộ cài đã đóng trước khi tới nút $Label." }
        $window = $Process.MainWindowHandle
        $button = [InstallerWindow]::GetDlgItem($window, 1)
        if ($button -ne [IntPtr]::Zero -and [InstallerWindow]::IsWindowEnabled($button)) {
            $text = [Text.StringBuilder]::new(128)
            [void][InstallerWindow]::SendMessage($button, 0x000D, [IntPtr]128, $text)
            if ($text.ToString().Normalize().Replace('&', '') -eq $Label) {
                if ($ExpectedLabel -and ![InstallerWindow]::HasLabel($window, $ExpectedLabel)) {
                    throw "Bộ cài hiển thị sai nhãn $ExpectedLabel."
                }
                if (-not [InstallerWindow]::PostMessage($window, 0x0111, [IntPtr]1, $button)) {
                    throw "Không gửi được lệnh bấm nút $Label."
                }
                return
            }
        }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $limit)
    throw "Không tìm thấy nút $Label."
}

function Assert-Started([string]$From) {
    $limit = [DateTime]::UtcNow.AddSeconds(15)
    while (!(Test-Path -LiteralPath $started) -and [DateTime]::UtcNow -lt $limit) {
        Start-Sleep -Milliseconds 100
    }
    if (!(Test-Path -LiteralPath $started) -or (Get-Content -LiteralPath $started -Raw) -ne 'ok') {
        throw "Ứng dụng không mở đúng từ $From."
    }
    Remove-Item -LiteralPath $started
    Write-Host "Đã xác nhận mở ứng dụng từ $From."
}

# NSIS expects /D last, without quotes around the directory.
$process = Start-Process -FilePath $setup -ArgumentList "/D=$installed" -PassThru
try {
    Click-InstallerButton $process 'Cài đặt'
    Click-InstallerButton $process 'Hoàn thành' 'Mở OpenWhispr'
    if (!$process.WaitForExit(15000) -or $process.ExitCode -ne 0) { throw 'Bộ cài kết thúc với lỗi.' }
    Assert-Started 'màn hình hoàn tất'

    if (!(Test-Path -LiteralPath $link)) { throw 'Thiếu lối tắt trong menu Start.' }
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($link)
    if ($shortcut.TargetPath -ne (Join-Path $installed 'OpenWhispr.exe') -or
        $shortcut.Arguments -ne '--show-settings' -or
        $shortcut.WorkingDirectory -ne $installed) {
        throw 'Lối tắt menu Start có cấu hình sai.'
    }
    Start-Process -FilePath $link
    Assert-Started 'lối tắt menu Start'

    $uninstall = Start-Process -FilePath (Join-Path $installed 'GoCaiDat.exe') -ArgumentList '/S', "_?=$installed" -PassThru
    if (!$uninstall.WaitForExit(15000) -or $uninstall.ExitCode -ne 0 -or (Test-Path -LiteralPath $link)) {
        throw 'Gỡ cài đặt chưa xóa lối tắt trong menu Start.'
    }
} finally {
    if (!$process.HasExited) { Stop-Process -Id $process.Id -Force }
}
