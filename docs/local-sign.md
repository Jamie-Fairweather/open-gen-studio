# Installing a locally signed MSIX on a test PC

`bun run desktop:pack:msix:local` signs the package with a self-signed dev certificate (see [packaging/msix/README.md](../packaging/msix/README.md#local-sideload-test-optional)). Windows installs an MSIX only when it trusts the signer, so a test PC that doesn't have `devcert.pfx` needs the certificate imported first.

Import it into **Trusted People** only. That store is what Windows checks for app packages. Never import a self-signed certificate into **Trusted Root Certification Authorities**: a root certificate is trusted for everything (websites, code, email), and anyone holding its private key could then impersonate any site to that PC.

In an **admin** PowerShell on the test PC:

```powershell
$msix = "C:\Users\<you>\Downloads\OpenGenStudio_<version>_x64.msix"

# Check who signed it before you trust it.
$sig = Get-AuthenticodeSignature $msix
$sig.SignerCertificate | Format-List Subject, Issuer, Thumbprint, NotAfter

# Trust that signer for app packages only, then install.
$sig.SignerCertificate | Export-Certificate -FilePath "$env:TEMP\OpenGenStudio.cer"
Import-Certificate -FilePath "$env:TEMP\OpenGenStudio.cer" -CertStoreLocation Cert:\LocalMachine\TrustedPeople
Add-AppxPackage -Path $msix
```

When you're done testing, remove the certificate again (use the thumbprint printed above):

```powershell
Remove-Item "Cert:\LocalMachine\TrustedPeople\<thumbprint>"
```

If an earlier test followed the old version of this note and imported the certificate into `Cert:\LocalMachine\Root`, remove it from there the same way.
