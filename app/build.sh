#!/bin/bash
# Build dist/Kashkol.app
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="$PATH:/opt/homebrew/bin"
./build-core.sh
xcodegen generate -q
xcodebuild -quiet -project Kashkol.xcodeproj -scheme Kashkol -configuration Release -derivedDataPath build/derived build
rm -rf ../dist/Kashkol.app
mkdir -p ../dist
ditto build/derived/Build/Products/Release/Kashkol.app ../dist/Kashkol.app
echo "Built dist/Kashkol.app"
