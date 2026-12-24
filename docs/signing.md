# The signing key

Android installs an update only over an app that was signed with the same key. AndroGsi's builds take the key from the repository secret `ANDROID_KEYSTORE`: a PKCS12 keystore in base64, with the password `android` and one private key in it. Without the secret the build still works, but it is signed with a key made for that run, its file name says `one-time-key`, and it neither updates another build nor can be updated.

## Make the key once

On Windows, in PowerShell. Nothing has to be installed.

```powershell
$c = New-SelfSignedCertificate -Type Custom -Subject "CN=AndroGsi" -KeyAlgorithm RSA -KeyLength 2048 -KeyExportPolicy Exportable -NotAfter (Get-Date).AddYears(30) -CertStoreLocation Cert:\CurrentUser\My
Export-PfxCertificate -Cert $c -FilePath "$HOME\androgsi-key.pfx" -Password (ConvertTo-SecureString "android" -AsPlainText -Force)
[Convert]::ToBase64String([IO.File]::ReadAllBytes("$HOME\androgsi-key.pfx")) | Set-Clipboard
```

With Java, on any computer: `keytool -genkeypair -storetype PKCS12 -keystore androgsi-key.pfx -storepass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10950 -dname CN=AndroGsi`, then `base64 -w0 androgsi-key.pfx`.

Then on GitHub: the repository's Settings > Secrets and variables > Actions > New repository secret. Name `ANDROID_KEYSTORE`, value: the text in base64.

## Keep a copy

GitHub never shows a secret again. Keep `androgsi-key.pfx` in a private place, such as a USB stick or your own cloud storage. Whoever has it can sign an app that passes for AndroGsi, so never commit it or send it to anyone. If it is lost, no later build can update the installed app.
