# Shared by Get-RaisedRisks.ps1: the level and the first sentence of a `## Risk` section, and the release PR section.

# `Level: <low|medium|high>.` of the `## Risk` section of a body (outside code fences); $null without one.
function Get-RiskLevel([string]$Body) {
  $sec = Get-RiskSection $Body
  if ($sec -match '(?im)^\s*Level:\s*(low|medium|high)\b') { return $Matches[1].ToLowerInvariant() }
  $null
}

function Get-RiskSection([string]$Body) {
  if (-not $Body) { return '' }
  $fence = $false; $in = $false; $lines = @()
  foreach ($l in ($Body -split "`r?`n")) {
    if ($l -match '^\s*(```|~~~)') { $fence = -not $fence; if ($in) { $lines += $l }; continue }
    if (-not $fence -and $l -match '^##\s+Risk\s*$') { $in = $true; continue }
    if (-not $fence -and $in -and $l -match '^##\s') { break }
    if ($in) { $lines += $l }
  }
  ($lines -join "`n").Trim()
}

# First sentence of the section text after the `Level: <level>.` prefix; the whole first line when it has no full stop.
function Get-RiskSentence([string]$Body) {
  $sec = Get-RiskSection $Body
  if (-not $sec) { return '' }
  $text = ($sec -replace '(?im)^\s*Level:\s*(low|medium|high)\b\.?\s*', '' -replace '\s+', ' ').Trim()
  if ($text -match '^(.+?[.!?])(\s|$)') { return $Matches[1] }
  $text
}

# $Items: objects with number, title, issueLevel, prLevel, sentence. Returns the markdown section.
function Format-RisksAboveSection($Items) {
  $out = @('## Risks above plan', '')
  $items = @($Items | Where-Object { $_ })
  if ($items.Count -eq 0) { $out += 'None.' }
  else {
    foreach ($i in ($items | Sort-Object number)) {
      $il = if ($i.issueLevel) { $i.issueLevel } else { 'unknown' }
      $pl = if ($i.prLevel) { $i.prLevel } else { 'unknown' }
      $s = if ($i.sentence) { " $($i.sentence)" } else { '' }
      $out += "- #$($i.number) $($i.title): issue $il, pull request $pl.$s"
    }
  }
  $out -join "`n"
}

Export-ModuleMember -Function Get-RiskLevel, Get-RiskSentence, Format-RisksAboveSection
