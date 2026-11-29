# Dot-sourced by verify.ps1 (project.json verify.env): puts cargo on PATH for a fresh shell.
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if ((Test-Path -LiteralPath $cargoBin) -and (($env:PATH -split ';') -notcontains $cargoBin)) {
    $env:PATH = "$cargoBin;$env:PATH"
}
