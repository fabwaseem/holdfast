# Installing Holdfast

Get the file for your system from the [releases page](https://github.com/fabwaseem/holdfast/releases). There is no release yet.

## Check the download

Each release has a `SHA256SUMS.txt`. Compare its line for your file with what your computer works out:

| System | Command |
|---|---|
| Windows, PowerShell | `Get-FileHash .\the-file.exe` |

If they differ, delete the file.

## Windows

Windows 10 22H2 or Windows 11. The installer isn't signed, so SmartScreen may say "Windows protected your PC". If the checksum matches, choose **More info**, then **Run anyway**.

It installs for your account only and needs no administrator rights. If Microsoft's WebView2 is missing, the installer downloads it from Microsoft.

## macOS and Linux

Not supported yet. The code for them is written but has never been built or run there. Contributions are welcome.

## Removing it

Uninstall it like any program. Your backups stay where they are. Holdfast's own records stay too, in the folder shown under **Settings, Your data**. Delete that folder to remove them. Saved passwords are under "Holdfast" in your system's password store.
