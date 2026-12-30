#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --release --locked
app=target/Cipetpet.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp Info.plist "$app/Contents/"
cp ../cipetpet/test/fixtures/audio/clip01.wav "$app/Contents/Resources/sample.wav"
cp target/release/cipetpet-mic "$app/Contents/MacOS/"
codesign --force --sign - "$app"
codesign --verify "$app"
ditto -c -k --keepParent "$app" target/Cipetpet-DemoApp-macos-arm64.zip
