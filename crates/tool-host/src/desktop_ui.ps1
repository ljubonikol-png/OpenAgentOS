$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
try {
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    Add-Type -Name Dpi -Namespace OpenAgent -MemberDefinition '[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
    [OpenAgent.Dpi]::SetProcessDPIAware() | Out-Null
    $p = $env:OPENAGENT_UI_INPUT | ConvertFrom-Json
    $result = $null
    switch ($p.action) {
        'windows' {
            $items = [System.Windows.Automation.AutomationElement]::RootElement.FindAll(
                [System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
            $windows = @()
            foreach ($item in $items) {
                try {
                    $c = $item.Current
                    if ($c.NativeWindowHandle -ne 0) {
                        $process = ''
                        try { $process = (Get-Process -Id $c.ProcessId -ErrorAction Stop).ProcessName } catch {}
                        $windows += @{ hwnd = $c.NativeWindowHandle; title = $c.Name; process_id = $c.ProcessId; process = $process }
                    }
                } catch {}
            }
            $result = @{ windows = $windows }
        }
        'tree' {
            $window = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new([long]$p.hwnd))
            if ($null -eq $window) { throw 'Window not found' }
            $items = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
            $offset = [Math]::Max(0, [int]$p.offset)
            $limit = if ($p.limit) { [Math]::Max(1, [int]$p.limit) } else { 100 }
            $elements = @()
            for ($i = $offset; $i -lt [Math]::Min($items.Count, $offset + $limit); $i++) {
                try {
                    $c = $items.Item($i).Current
                    $elements += @{ index = $i; name = $c.Name; automation_id = $c.AutomationId; control_type = $c.ControlType.ProgrammaticName; enabled = $c.IsEnabled; offscreen = $c.IsOffscreen }
                } catch {}
            }
            $result = @{ elements = $elements; total = $items.Count; offset = $offset }
        }
        'element' {
            $window = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new([long]$p.hwnd))
            if ($null -eq $window) { throw 'Window not found' }
            $items = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
            $index = [int]$p.index
            if ($index -lt 0 -or $index -ge $items.Count) { throw 'Element index out of range' }
            $element = $items.Item($index)
            switch ($p.operation) {
                'focus' { $element.SetFocus() }
                'invoke' {
                    $pattern = $element.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
                    ([System.Windows.Automation.InvokePattern]$pattern).Invoke()
                }
                'set_value' {
                    $pattern = $element.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
                    ([System.Windows.Automation.ValuePattern]$pattern).SetValue([string]$p.value)
                }
                default { throw 'Unknown element operation' }
            }
            $result = @{ completed = $true }
        }
        'window' {
            $window = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new([long]$p.hwnd))
            if ($null -eq $window) { throw 'Window not found' }
            if ($p.operation -eq 'focus') { $window.SetFocus() }
            else {
                $pattern = [System.Windows.Automation.WindowPattern]$window.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern)
                switch ($p.operation) {
                    'close' { $pattern.Close() }
                    'minimize' { $pattern.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Minimized) }
                    'maximize' { $pattern.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Maximized) }
                    'restore' { $pattern.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Normal) }
                    default { throw 'Unknown window operation' }
                }
            }
            $result = @{ completed = $true }
        }
        'mouse' {
            [System.Windows.Forms.Cursor]::Position = [System.Drawing.Point]::new([int]$p.x, [int]$p.y)
            if ($p.operation -ne 'move') {
                Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class OpenAgentMouse {
    [DllImport("user32.dll")]
    public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
}
'@
                $flags = switch ($p.operation) {
                    'left' { @(2, 4) }
                    'right' { @(8, 16) }
                    'double' { @(2, 4, 2, 4) }
                    'middle' { @(32, 64) }
                    'down' { @(2) }
                    'up' { @(4) }
                    'scroll' { @(2048) }
                    default { throw 'Unknown mouse operation' }
                }
                foreach ($flag in $flags) {
                    [OpenAgentMouse]::mouse_event([uint32]$flag, 0, 0, $(if ($p.operation -eq 'scroll') { [BitConverter]::ToUInt32([BitConverter]::GetBytes([int]$p.value), 0) } else { [uint32]0 }), [UIntPtr]::Zero)
                    Start-Sleep -Milliseconds 40
                }
            }
            $result = @{ completed = $true }
        }
        'keys' {
            [System.Windows.Forms.SendKeys]::SendWait([string]$p.keys)
            $result = @{ completed = $true }
        }
        'clipboard_read' { $result = @{ text = [System.Windows.Forms.Clipboard]::GetText() } }
        'clipboard_write' {
            [System.Windows.Forms.Clipboard]::SetText([string]$p.text)
            $result = @{ completed = $true }
        }
        'screenshot' {
            $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
            $bitmap = [System.Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
            $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
            try {
                $graphics.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bitmap.Size)
                $dir = Join-Path $env:LOCALAPPDATA 'OpenAgentOS\screenshots'
                [System.IO.Directory]::CreateDirectory($dir) | Out-Null
                $path = Join-Path $dir ([Guid]::NewGuid().ToString() + '.png')
                $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
                $result = @{ path = $path; width = $bounds.Width; height = $bounds.Height; left = $bounds.Left; top = $bounds.Top }
            } finally { $graphics.Dispose(); $bitmap.Dispose() }
        }
        'chrome_open' {
            $candidates = @(
                (Join-Path $env:ProgramFiles 'Google\Chrome\Application\chrome.exe'),
                (Join-Path ([Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) 'Google\Chrome\Application\chrome.exe'),
                (Join-Path $env:LOCALAPPDATA 'Google\Chrome\Application\chrome.exe')
            )
            $chrome = $candidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
            if (-not $chrome) { throw 'Google Chrome was not found' }
            if ($p.url) {
                $uri = [Uri]::new([string]$p.url)
                if ($uri.Scheme -notin @('http', 'https')) { throw 'URL must use HTTP or HTTPS' }
                Start-Process -FilePath $chrome -ArgumentList $uri.AbsoluteUri
            } else { Start-Process -FilePath $chrome }
            $result = @{ started = $true; browser = 'Chrome' }
        }
        default { throw 'Unknown desktop action' }
    }
    ConvertTo-Json -InputObject $result -Depth 12 -Compress
} catch {
    ConvertTo-Json -InputObject @{ error = $_.Exception.Message } -Compress
    exit 1
}
