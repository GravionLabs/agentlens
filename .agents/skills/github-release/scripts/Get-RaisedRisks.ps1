<#
.SYNOPSIS
  Prints the `## Risks above plan` section of the release pull request: the merged pull requests of the release range with the label `risk-raised`.
.DESCRIPTION
  Read-only. Per pull request: number, title, the level of the closed issue's `## Risk`, the level of the pull request's `## Risk` and the first
  sentence of the latter. Without such pull requests the section says `None.`. Default range: pull requests merged into -Base since the last tag
  on origin/<default>, like `merged_prs` of github-pull-request. -PrsFile (JSON array of {number,title,body,issueBody}) replaces the gh calls.
.PARAMETER Base
  Release branch whose merged pull requests are collected, default release/next.
.PARAMETER Since
  Date (yyyy-MM-dd) after which pull requests count; default: the date of the last v<x.y.z> tag.
.PARAMETER PrsFile
  JSON file instead of gh (tests).
#>
[CmdletBinding()]
param([string]$Base = 'release/next', [string]$Since, [string]$PrsFile)
$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'RaisedRisks.psm1') -Force
if ($PrsFile) { $prs = @(Get-Content -Raw $PrsFile | ConvertFrom-Json | Where-Object { $_ }) }
else {
  if (-not $Since) {
    $tag = git tag --list 'v*' --sort=-v:refname | Where-Object { $_ -match '^v\d+\.\d+\.\d+$' } | Select-Object -First 1
    if ($tag) { $Since = (git log -1 --format=%cs $tag) }
  }
  $a = @('pr', 'list', '--base', $Base, '--state', 'merged', '--label', 'risk-raised', '--limit', '200', '--json', 'number,title,body,closingIssuesReferences')
  if ($Since) { $a += @('--search', "merged:>=$Since") }
  $raw = & gh @a
  if ($LASTEXITCODE -ne 0) { [Console]::Error.WriteLine('gh pr list failed'); exit 1 }
  $prs = @(foreach ($p in ($raw | Out-String | ConvertFrom-Json)) {
      $ib = ''
      foreach ($r in @($p.closingIssuesReferences)) {
        $b = & gh issue view $r.number --json body --jq .body 2>$null
        if ($LASTEXITCODE -eq 0 -and (Get-RiskLevel ($b -join "`n"))) { $ib = $b -join "`n"; break }
      }
      [pscustomobject]@{ number = $p.number; title = $p.title; body = $p.body; issueBody = $ib }
    })
}
$items = foreach ($p in $prs) {
  [pscustomobject]@{
    number = $p.number; title = $p.title
    issueLevel = Get-RiskLevel $p.issueBody; prLevel = Get-RiskLevel $p.body; sentence = Get-RiskSentence $p.body
  }
}
Format-RisksAboveSection $items
