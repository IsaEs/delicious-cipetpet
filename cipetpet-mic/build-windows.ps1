$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
New-Item -ItemType Directory -Force target/demo | Out-Null
Copy-Item target/release/cipetpet-mic.exe target/demo/Cipetpet.exe
Copy-Item ../cipetpet/test/fixtures/audio/clip01.wav target/demo/sample.wav
Copy-Item ../LICENSE,README.md target/demo/
Compress-Archive -Path target/demo/* -DestinationPath target/Cipetpet-DemoApp-windows-x64.zip -Force
