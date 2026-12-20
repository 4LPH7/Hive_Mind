$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationFramework,System.Windows.Forms
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$window = [Windows.Markup.XamlReader]::Parse(@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Title="Hive Mind  /  Setup" Width="720" Height="720" MinWidth="520" MinHeight="450" WindowStartupLocation="CenterScreen" FontFamily="Segoe UI" FontSize="14" Background="#F6F7FA" Foreground="#202236">
<Window.Resources>
<Style TargetType="Button"><Setter Property="Padding" Value="16,7"/><Setter Property="Margin" Value="8,0,0,0"/><Setter Property="Cursor" Value="Hand"/><Setter Property="Background" Value="White"/><Setter Property="BorderBrush" Value="#BCC1CF"/></Style>
<Style TargetType="TextBox"><Setter Property="Padding" Value="8"/><Setter Property="BorderBrush" Value="#BCC1CF"/></Style>
<Style TargetType="TextBlock"><Setter Property="TextWrapping" Value="Wrap"/><Setter Property="Margin" Value="0,6"/></Style>
</Window.Resources>
<DockPanel>
<Border DockPanel.Dock="Top" Background="#202236" Padding="28,16"><StackPanel>
<TextBlock Name="brand" Foreground="#FFCB66" FontWeight="Bold"/>
<TextBlock Text="Shared memory for your coding agents" Foreground="White" FontSize="24" FontWeight="SemiBold"/>
</StackPanel></Border>
<ScrollViewer VerticalScrollBarVisibility="Auto"><StackPanel Margin="28,14">
<TextBlock Text="1   Choose your folders" FontSize="19" FontWeight="SemiBold"/>
<TextBlock Text="Vault  /  Markdown notes your agents can read. Keep secrets outside this folder."/>
<DockPanel><Button DockPanel.Dock="Right" Name="pickVault">Browse</Button><TextBox Name="vault"/></DockPanel>
<TextBlock Text="Projects  /  Parent folder of your code repositories"/>
<DockPanel><Button DockPanel.Dock="Right" Name="pickProjects">Browse</Button><TextBox Name="projects"/></DockPanel>
<TextBlock Name="info" Foreground="#50596A"/>
<CheckBox Name="demo" Margin="0,6">Add a demo note (keeps any existing note)</CheckBox>
<CheckBox Name="shortcut" IsChecked="True" Margin="0,6">Create a Hive Mind shortcut in my Start menu</CheckBox>
<DockPanel Margin="0,12"><Button DockPanel.Dock="Right" Name="install" Background="#FFCB66" BorderBrush="#DAA53B" FontWeight="Bold">Install and check</Button><TextBlock Name="state" Text="No administrator access needed."/></DockPanel>
<TextBox Name="log" Visibility="Collapsed" Height="110" IsReadOnly="True" TextWrapping="Wrap" VerticalScrollBarVisibility="Auto"/>
<TextBlock Text="2   Connect an agent" FontSize="19" FontWeight="SemiBold"/>
<TextBlock Text="After installation, merge the settings below into the indicated file. Keep your other entries. Restart the agent and ask it to call hive_status. For the demo, ask it to call hive_context for project demo and identify the database (SQLite)."/>
<DockPanel Margin="0,8"><Button DockPanel.Dock="Right" Name="copy">Copy settings</Button><ComboBox Name="client" Padding="8" SelectedIndex="0"><ComboBoxItem>Codex</ComboBoxItem><ComboBoxItem>Claude Code / Antigravity</ComboBoxItem></ComboBox></DockPanel>
<TextBlock Name="location"/>
<TextBox Name="settings" IsReadOnly="True" FontFamily="Consolas" TextWrapping="Wrap"/>
<TextBlock Text="Save project decisions in projects/&lt;project-name&gt;/_memory.md inside your vault. Hive reads notes through MCP. You or an agent with file access can edit them."/>
<Button Name="remove" HorizontalAlignment="Left" Margin="0,16,0,0">Uninstall Hive</Button>
</StackPanel></ScrollViewer></DockPanel></Window>
'@)
foreach ($name in 'brand','vault','projects','pickVault','pickProjects','info','demo','shortcut','install','state','log','copy','client','location','settings') {
    Set-Variable -Name $name -Value $window.FindName($name)
}
$brand.Text = 'HIVE MIND    /    ' + $env:HIVE_SETUP_VERSION
$vault.Text = $env:HIVE_SETUP_VAULT
$projects.Text = $env:HIVE_SETUP_PROJECTS
$info.Text = 'Install or update: ' + $env:HIVE_SETUP_DEST
if ($env:HIVE_SETUP_CONFIG) { $info.Text += [Environment]::NewLine + 'Using existing settings: ' + $env:HIVE_SETUP_CONFIG }
$vault.IsReadOnly = $env:HIVE_SETUP_CONFIG -or $env:HIVE_VAULT
$projects.IsReadOnly = $env:HIVE_SETUP_CONFIG -or $env:HIVE_PROJECTS
$pickVault.IsEnabled = !$vault.IsReadOnly
$pickProjects.IsEnabled = !$projects.IsReadOnly
function Select-Folder($field) {
    $dlg = New-Object System.Windows.Forms.FolderBrowserDialog
    $dlg.SelectedPath = $field.Text
    if ($dlg.ShowDialog() -eq 'OK') { $field.Text = $dlg.SelectedPath }
    $dlg.Dispose()
}
$pickVault.Add_Click({ Select-Folder $vault })
$pickProjects.Add_Click({ Select-Folder $projects })
function Show-Settings {
    $entry = ($env:HIVE_SETUP_CLIENTS -split '\n\n')[$client.SelectedIndex] -split '\n',2
    $location.Text = $entry[0]
    $settings.Text = $entry[1]
}
Show-Settings
$client.Add_SelectionChanged({ Show-Settings })
$copy.Add_Click({ [Windows.Clipboard]::SetText($settings.Text); $state.Text = 'Settings copied.' })
$install.Add_Click({
    $log.Visibility = 'Visible'
    $state.Text = 'Installing and indexing notes...'
    $install.IsEnabled = $false
    try {
        $options = @('install','--vault',$vault.Text,'--projects',$projects.Text)
        if ($demo.IsChecked) { $options += '--demo' }
        $ErrorActionPreference = 'Continue'
        $result = & $env:HIVE_SETUP_EXE @options 2>&1
        $ErrorActionPreference = 'Stop'
        $log.Text = $result -join [Environment]::NewLine
        if ($LASTEXITCODE -ne 0) { $state.Text = 'Setup failed. Check the details below.'; return }
        $state.Text = 'Installed. Connect your agent below.'
        if ($shortcut.IsChecked) {
            $link = (New-Object -ComObject WScript.Shell).CreateShortcut([IO.Path]::Combine([Environment]::GetFolderPath('Programs'),'Hive Mind.lnk'))
            $link.TargetPath = $env:HIVE_SETUP_DEST
            $link.Arguments = 'setup'
            $link.Save()
        }
    } catch { $log.Text += [Environment]::NewLine + $_.Exception.Message; $state.Text = 'Check the details below.' }
    finally { $install.IsEnabled = $true }
})
$remove = $window.FindName('remove')
$remove.Add_Click({
    if ([Windows.MessageBox]::Show('Remove the installed Hive executable and Start menu shortcut? Notes, state and settings will be kept. Close your agents first.', 'Uninstall Hive', 'YesNo', 'Question', 'No') -ne 'Yes') { return }
    $ErrorActionPreference = 'Continue'
    $output = & $env:HIVE_SETUP_EXE uninstall 2>&1
    $ok = $LASTEXITCODE -eq 0
    [void][Windows.MessageBox]::Show(($output -join [Environment]::NewLine), 'Uninstall Hive')
    if ($ok) { $window.Close() }
})
$null = $window.ShowDialog()
