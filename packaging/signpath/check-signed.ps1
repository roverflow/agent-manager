# Fails unless every file has a signature that Windows trusts.
param([Parameter(Mandatory)][string[]]$Files)

$ErrorActionPreference = 'Stop'
foreach ($file in $Files) {
  $signature = Get-AuthenticodeSignature -LiteralPath $file
  if ($signature.Status -ne 'Valid') { throw "$file is not signed: $($signature.StatusMessage)" }
  Write-Host "$file is signed by $($signature.SignerCertificate.Subject)"
}
