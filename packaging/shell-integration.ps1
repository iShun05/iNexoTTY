# Integración de PowerShell con iNexoTTY: anuncia el directorio (OSC 7) y marca
# el prompt (OSC 133). Añade a tu $PROFILE:
#   . 'C:\Ruta\a\shell-integration.ps1'
if ($env:TERM_PROGRAM -eq 'iNexoTTY' -and -not $global:_inexottyIntegration) {
  $global:_inexottyIntegration = $true
  $global:_inexottyPrompt = $function:prompt
  function global:prompt {
    $esc = [char]27; $bel = [char]7
    $ok = $?
    $path = (Get-Location).ProviderPath
    $url = ''
    if ((Get-Location).Provider.Name -eq 'FileSystem') {
      $url = "file://$($env:COMPUTERNAME)/" + (($path -replace '\\', '/') -replace '%', '%25' -replace ' ', '%20')
    }
    $out = "$esc]133;D$bel"
    if ($url) { $out += "$esc]7;$url$bel" }
    $out += "$esc]133;A$bel"
    $out + (& $global:_inexottyPrompt)
  }
}
