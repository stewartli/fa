1. Start fa background job in Windows 11 


```powershell
# .bat/.cmd script
@echo off
start "" /B "C:\Path\To\Your\program.exe" --arg1

# .ps1 script 
Start-Process -FilePath "C:\Path\To\Your\program.exe" -ArgumentList "--arg1", "--arg2" -WindowStyle Hidden

powershell.exe -NoProfile -ExecutionPolicy Bypass -File "C:\Path\To\Your\script.ps1"
C:\Path\To\program.exe & 
```


2. Set env vars in Windows 11  


```powershell
# temporary 
$env:MY_VAR = "some_value"
$env:Path += ";C:\new\folder\path"

echo $env:MY_VAR
$env:MY_VAR = $null

Get-ChildItem Env:MY_VAR
Remove-Item Env:MY_VAR

# permanent
[Environment]::SetEnvironmentVariable("MY_VAR", "some_value", "User")
[Environment]::SetEnvironmentVariable("MY_VAR", "some_value", "Machine")
[Environment]::SetEnvironmentVariable("MY_VAR", $null, "User")
[Environment]::GetEnvironmentVariable("Path", "User")
[Environment]::GetEnvironmentVariable("Path", "User") -split ";"
```


3. 

```bash

arg2

```


